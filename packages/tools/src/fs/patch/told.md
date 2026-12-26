Add, change, delete or move files with a patch: the input is the patch's text, as in:
*** Begin Patch
*** Add File: notes/new.txt
+first line
+
+third line
*** Update File: src/main.rs
@@ fn main() {
     let a = 1;
-    old(a);
+    new(a);
 }
*** Delete File: old.txt
*** End Patch
- `*** Update File: <path>` may be followed by `*** Move to: <path>`, then by hunks. A hunk starts with a line `@@` (or `@@ <a whole line above the change>`, to say where), then its lines, each starting with ` ` (kept: three around each change), `-` (removed) or `+` (added). Every added line starts with `+`, blank ones too.
- Paths are relative to the workspace root; a path outside it is refused. `Add File` does not overwrite a file: change an existing one with `Update File`, or `Delete File` then `Add File` to rewrite it. Missing directories are created and line endings are kept.
- A patch is applied whole or not at all, and one patch may add and change many files: make the changes that belong together in one patch rather than one file per call. A large piece of new work goes in parts that can each be run and checked.
- Read a file before changing it. A patch that applied needs no read to check it (the call fails when it does not), and one whose lines are not found names every file they were not found in, each as it is now, numbered, when it is short (else its nearest lines with those around them): write the next one from that, with no read first.
- A reply cut off at your output limit applies only the files written whole before the cut, and says where it stopped.
