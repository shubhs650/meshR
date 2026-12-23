# The text of a STEP file

Code: `crates/step_file`. It reads ISO 10303-21, the text format of STEP, and knows no entity by name. What a `CIRCLE` means is up to
`geom_source`.

| Part of a file | What is made of it |
|---|---|
| `HEADER` | its three or more entities, as they are |
| `DATA`, once or more | each `#12 = NAME(...)`, and each complex entity `#12 = (A(...) B(...))` as a list of parts |
| `ANCHOR`, `REFERENCE`, `SIGNATURE` of edition 3 | skipped. A reference into another file has no entity here, so using one is a named refusal later |
| Values | integers, reals, strings, `.ENUMERATIONS.`, `"binary"`, `#references`, lists, typed values, `$` and `*` |
| Strings | `''`, `\\\\`, `\\X\\hh`, `\\X2\\...\\X0\\`, `\\X4\\...\\X0\\` and `\\S\\c` become characters. Bytes above 127 are taken as UTF-8 if they are that, and as Latin-1 if not, as many programs write them |

## Refusals

`step-syntax`, with the line: anything that the grammar doesn't allow, a number that has no finite value, two entities with one number, a
list nested deeper than 100, and a file that ends before `ENDSEC`. A file isn't mended by guessing.

Real files leave out `END-ISO-10303-21;` after the last section or have text behind it. Both are harmless and allowed.

## Sources

The grammar is that of ISO 10303-21, as the Library of Congress and the
[STEP Tools page on the format](https://www.steptools.com/stds/step/IS_final_p21e3.html) describe it.
