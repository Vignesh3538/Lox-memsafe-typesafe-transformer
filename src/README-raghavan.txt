We could not get Dart to work, and Dart was required as per the original
instructions.

However, Github copilot provided this other way to build the clox
executable:

cd /home/raghavan/Courses/ProgLangs/craftinginterpreters
make -f util/c.make NAME=clox MODE=release SOURCE_DIR=c
cp build/clox .

Run a program as follows:

./clox sample_prog.lox

Or, run

./clox

and type the program inside its prompt.

Also, I added the function printByteCodes in vm.c, and called this function from the interpret() function in the same file.
