<div align="center">

# 🦀 Lox-Transformer

**Inserts `drop` statements into restricted-Lox programs so that every heap string is freed exactly once — statically, in pure Rust.**

![Rust](https://img.shields.io/badge/Rust-std%20only-orange?logo=rust)
![Dependencies](https://img.shields.io/badge/dependencies-none-brightgreen)
![Input](https://img.shields.io/badge/input-foo.lox-blue)
![Output](https://img.shields.io/badge/output-foo__o.lox-blueviolet)
![Exit](https://img.shields.io/badge/exit-0%20ok%20%7C%201%20error-lightgrey)

</div>

---

## 📌 At a glance

| | |
|---|---|
| **Input** | `foo.lox`: a program in the restricted Lox subset (no `drop` statements) |
| **Output** | `foo_o.lox`: the same program plus `drop` statements, **or** an error and no output file |
| **Guarantees** | no use-after-free · no double drop · no leak · no type error · same printed output |
| **Never** | deletes, reorders or edits an input line; adds only `drop` lines (and an `else { }` block to hold them) |

---

## 🚀 Quick start

```bash
cargo build
cargo run --bin Lox-transformer -- foo.lox
```

| Result | What you get |
|---|---|
| ✅ Success | `foo_o.lox` written **next to** `foo.lox`, exit code **0** |
| ❌ Error | `Analysis Error: …` on stderr, **no** file written, exit code **1** |

> [!NOTE]
> On error, an older `foo_o.lox` from a previous run is **not** deleted.

---

## 🗂️ Project layout

```text
Lox-transformer/
├── Cargo.toml
├── src/
│   └── main.rs        # the whole tool (~1,060 lines, standard library only)
├── our-tests/         # our test programs (*.lox)
├── AI-Usage.txt       # AI-generated line ranges
└── <slides>.pdf       # design slides
```

---

## 📜 Accepted input language

| Item | Accepted form |
|---|---|
| **Values** | Number (non-negative integer literals, stored as `f64`) · Bool (`true`, `false`) · String (`"…"`, no `"` inside) |
| **Statements** | `var x = e;` · `x = e;` · `print x;` · `input x;` · `if (e) {…} else {…}` · `while (e) {…}` |
| **Expressions** | a literal · a variable · `var op var`, with `op` ∈ `+ - == < <= > >=` |
| **Layout** | one simple statement per line · `{`, `}` and `else` on their own lines · no nested `if`/`while` |
| **Names** | `[A-Za-z_][A-Za-z0-9_]*`, declared before use, unique within a scope (shadowing allowed in inner blocks) |
| **Comments** | `//` comment lines and trailing comments, also on `{` / `}` / `else` lines |
| **Line endings** | LF or CRLF |

---

## 🧭 Pipeline

```mermaid
flowchart LR
    IN([foo.lox]) --> P[Parse]
    P --> R[Resolve scopes]
    R --> T[Type check]
    T --> L[String liveness]
    L --> D[Alias classes + drops]
    D --> OUT([foo_o.lox])
    P -. error .-> ERR([stderr + exit 1])
    R -. error .-> ERR
    T -. error .-> ERR
    D -. error .-> ERR
    classDef p1 fill:#dbeafe,stroke:#2563eb,color:#1e3a8a
    classDef p2 fill:#dcfce7,stroke:#16a34a,color:#14532d
    classDef bad fill:#fee2e2,stroke:#dc2626,color:#7f1d1d
    class P,R,T p1
    class L,D p2
    class ERR bad
```

🔵 **Phase 1: type safety** &nbsp;&nbsp; 🟢 **Phase 2: heap memory management**

---

## 🌳 The AST

```text
Expr ::= IntLit(f64) | BoolLit(bool) | StrLit(text)
       | Var(name, var_id)
       | BinOp(Var, op, Var)                  operands are always variables

Stmt ::= VarDecl(name, var_id, Expr) | Assign(name, var_id, Expr)
       | Print(var) | Input(var)
       | If(cond, then: [Stmt], else: [Stmt]?)
       | While(cond, body: [Stmt])
       | Drop([name])                         created by Phase 2 only
```

| Field | Purpose |
|---|---|
| `stmt_id` | unique per statement; key for all per-statement facts (types, live sets) |
| `var_id` | unique per **declaration**, so shadowed variables are different variables |
| `line_num` | source line used in error messages |
| raw source lines | every statement, header, brace and `else` line, with its comments, is printed back unchanged |

---

## 🛡️ Phase 1: Type safety

### Design

| # | Choice | Why |
|---|---|---|
| 1 | Line-based parser; nesting rejected | the AST is only 2 levels deep |
| 2 | Scope resolution first | each declaration gets its own `var_id`; `var s = s;` reads the **outer** `s` |
| 3 | Type of a variable = a **set** ⊆ {Num, Bool, Str} | one set holds every type the variable may have, over all paths |
| 4 | Flow-sensitive | `x = e` / `var x = e` set x's type to e's type; `input x` makes x a Num |
| 5 | Merge by union | `if`: union of both branches · `while`: re-check the body until types stop changing |
| 6 | Strict operators | every operand must have **exactly one** type |
| 7 | Maybe-string rule | a variable that may be Str **or** another type cannot be read, printed or used as an operand |

### Type rules

| Construct | Allowed operand types → result |
|---|---|
| `a + b` | Num, Num → Num · Str, Str → Str |
| `a - b` | Num, Num → Num |
| `a < b`, `<=`, `>`, `>=` | Num, Num → Bool |
| `a == b` | same single type → Bool |
| `if (c)`, `while (c)` | `c` must be exactly Bool |
| {Num, Bool} variable | may be copied or printed; not an operand or condition |

### Algorithm

1. **Parse** lines into the AST, keeping the original text.
2. **Resolve** every name to a `var_id`, searching from the innermost scope outward.
3. **Walk** the statements in order, tracking each variable's type set.
4. **Check** every operator and condition against the type rules; reject with the line number on failure.
5. **Merge** at `if` (union); repeat the loop body until stable at `while` (at most 3·|vars| + 1 rounds).

---

## 🧠 Phase 2: Heap memory management

### Key ideas

| Idea | Meaning |
|---|---|
| **String liveness** | a variable is *live* if its current string may still be read later (backward analysis) |
| **Alias class** | a group of live variables pointing to the **same** heap string |
| **One drop per class** | when no member of a class is live any more, emit one `drop` naming one member |
| **Deferred drop** (spec) | `drop x;` placed before statement S frees x **after** S's expression is evaluated |

### Where drops are placed

| Situation | Drop goes |
|---|---|
| Last reference overwritten (`x = e`, `input x`) | **before** that statement |
| Statement S reads a string for the last time | **before** S (freed after S reads it) |
| S creates a string that is never read | **after** S |
| String dead on entry to a branch or loop body | at the **start** of that block (an `else { }` is added if needed) |
| String live at a loop head but dead after the loop | right **after** the loop |
| String still tracked at block end but not needed later | at the **end** of the block |
| Aliasing differs between paths at a merge | ⛔ **reject**: no single placement is correct |

### Algorithm

1. **Liveness:** backward pass over string variables; loops repeat until stable (at most |vars| + 1 rounds).
2. **Walk forward**, keeping the alias classes of live string variables.
3. **New string** (literal or `a + b`): new class · **`x = y`**: x joins y's class · `x = x`: no change.
4. **Class dead after S:** drop one member (the earliest-declared one), before or after S as in the table.
5. **Branches and loops:** drop what is dead on entry; drop after the loop what dies there.
6. **Merge check:** at every `if` merge and loop back-edge, live variables must share strings in the same way on both paths, else reject.

---

## 🔍 Example (spec Example 3)

```diff
 var x = "hello";
 var y = "";
 var n = 0;
 input n;
 var k = 5;
 if (n < k)
 {
+drop y;
 y = x;
 }
+else
+{
+drop x;
+}
+drop y;
 print y;
```

| Added line | Reason |
|---|---|
| `drop y;` in **then** | the old `""` in y is overwritten |
| `drop x;` in **else** | on this path x is never read again |
| `drop y;` before `print y;` | deferred: freed **after** `print y` reads it |

> [!TIP]
> Adding `print x;` at the end makes the program **rejected**: x and y share a string on one path only, so no fixed placement frees it exactly once.

---

## ✅ Why accepted outputs are safe

| Guarantee | Reason |
|---|---|
| Live string variables really hold strings | maybe-string variables are never read (Phase 1) |
| One heap string ↔ one alias class | so it gets exactly one `drop` |
| No use-after-free | a class is dropped only when no member is read afterwards |
| No double drop | a class is removed from tracking once dropped |
| No leak | every class ends in a drop; nothing is live at program end |
| All paths agree | aliasing is checked at every merge and loop back-edge |

---

## ⛔ Error messages

Every error is printed as `Analysis Error: <message>`. Only the **first** error is reported.

| Stage | Message (`N` = line number) | Cause |
|---|---|---|
| Lexer | `Unexpected character: c` · `Unterminated string literal` | character outside the subset · missing closing `"` |
| Parser | `Line N: Invalid var declaration` · `Invalid print statement` · `Invalid input statement` · `Expected identifier after 'var'` | malformed statement |
| | `Line N: Expressions may only contain 1 literal/variable or 2 variables with 1 operator` | too many operators |
| | `Line N: Left operand must be a variable` · `Right operand must be a variable` | literal used as an operand |
| | `Line N: Invalid operator` · `Empty expression` · `Invalid expression` | bad expression |
| | `Line N: Invalid if/while condition format` | header not `if (e)` / `while (e)` |
| | `Line N: Expected '{', found '…'` (same for `'}'`) · `Expected '}', but reached EOF` | brace missing |
| | `Line N: Compound statements cannot be nested, or invalid stmt: …` | nested `if`/`while` |
| | `Line N: Unexpected start of statement` · `Unexpected tokens starting with ID x` · `Invalid statement in block` | unknown statement |
| Scopes | `Line N: Undeclared variable 'x'` · `Variable 'x' already declared in scope` | name errors |
| Types | `Line N: '+' operands must match (both Number or both String)` | a Number plus a String |
| | `Line N: '-' operands must be strictly Number` · `Relational ops require Number` · `'==' operands must match types strictly` | wrong operand types |
| | `Line N: If condition must be bool` · `While cond must be bool` | non-Bool condition |
| | `Line N: Variable 'x' has conflicting types on execution paths (including String)` · `Conflicting types in operands (including String)` · `Cannot print 'x' because it may be a String or another type` | maybe-string variable used |
| Drops | `Line N: Permissiveness error: Unable to reconcile divergent string aliasing across if/else branches.` | aliasing differs after `if` |
| | `Line N: Permissiveness error: String aliasing mutates unsafely across while loop iterations.` | aliasing differs between iterations |
| I/O | `Usage: …` · `Error reading file '…'` · `Error writing output file '…'` | wrong arguments or file problem |

---

## ⚙️ Implementation details

| Module | Key functions | Role |
|---|---|---|
| `lexer` | `tokenize` | one line → tokens; stops at `//` |
| `parser` | `parse`, `parse_block`, `parse_expr`, `check_and_consume_brace` | builds the AST; keeps raw lines and comments |
| `scope_resolver` | `resolve_stmt`, `declare`, `lookup` | assigns `var_id`s; one scope per `if`/`else`/`while` body |
| `type_checker` | `check_stmt`, `check_expr` | type sets before/after every statement |
| `drop_analyzer` | `compute_liveness`, `process_blocks`, `process_branch`, `partition_compatible` | liveness, alias classes, drop insertion, merge check |
| `main` | `transform_lox`, `reconstruct_ast`, `compute_output_filename` | runs the pipeline, prints the result, writes `<stem>_o.lox` |

| Aspect | Detail |
|---|---|
| **Data structures** | types: `HashMap<var_id, TypeSet>` per statement · live sets: `HashSet<var_id>` · alias state: `Vec<HashSet<var_id>>` |
| **Termination** | type sets and live sets only grow and are finite, so every loop fixpoint ends |
| **Output text** | original lines verbatim (indentation, comments); inserted lines: `drop a, b;`, and `else` / `{` / `}` when an `else` is added |
| **Dependencies** | none: Rust standard library only |

---

## 🧪 Running  tests

**Linux / macOS (bash)**

```bash
for f in tests/*.lox; do
  case "$f" in *_o.lox) continue;; esac
  cargo run -q --bin Lox-transformer -- "$f"; echo "$f -> exit $?"
done
```

**Windows (PowerShell)**

```powershell
Get-ChildItem tests\*.lox -Exclude *_o.lox | ForEach-Object {
  cargo run -q --bin Lox-transformer -- $_.FullName; "$($_.Name) -> exit $LASTEXITCODE"
}
```

> [!IMPORTANT]
> Outputs are written into `tests/` as `*_o.lox`; the loops skip them so they are not transformed again.

---

## ⚠️ Limitations

| Limitation | Example | Effect |
|---|---|---|
| Value-dependent safety is not detected | a type error inside `if (f)` where `f` is always `false` | rejected (static analysis) |
| Maybe-string variable whose string another variable also holds | `x = s;` on one path only, then `print x; print s;` | rejected, although `drop s;` at the end would be correct |
| Printing a literal | `print "hi";` | rejected: `print` takes a variable |
| UTF-8 byte-order mark (BOM) at file start | file saved as "UTF-8 with BOM" | rejected: `Unexpected character` |
| Lexer and end-of-file errors | `Unterminated string literal` | no line number in the message |
| One error per run | several mistakes in one file | only the first is reported |
| Lox reserved words not blocked as names | `var for = 1;` · `var drop = "a";` | accepted |
| Missing `;` after an assignment | `x = y` | accepted |
| Output formatting | any output | `drop` lines are not indented; consecutive `drop` lines are not merged; blank lines are removed; output uses LF line endings |