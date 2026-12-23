# Interactive PDF forms

Open a standard AcroForm PDF, choose **Forms**, select a field and edit its **Value**. Choose **Apply value** for text. Selecting a choice or toggling a checkbox also commits a change. You don't need to open Automations or import a script.

Ashina runs a limited set of JavaScript rules already embedded in the form. Opening, inspecting or viewing the document does not run those rules. Form edits require an unsigned, unencrypted PDF. XFA forms open in view-only mode on desktop.

## What happens when you apply a value

| Step | PDF event | Effect |
| --- | --- | --- |
| 1 | Keystroke (`/K`) | Check the complete entry with `event.willCommit` set to true. Individual keystrokes never run code. |
| 2 | Validate (`/V`) | Accept, normalize or reject the proposed value. A rejected text draft stays available for correction. |
| 3 | Calculate (`/C`) | Recompute each calculated field once in the form's `/CO` order, then any remaining calculations in stable page and field order. A later calculation can use an earlier result. |
| 4 | Format (`/F`) | Draw the edited and calculated values on the page. A formatted amount such as **$1,250.00** retains the numeric text **1250** for formulas and data exports. |

The input and its results form one undoable edit. Moving, resizing or restyling an existing field reapplies its display format without running its calculation again. Fields with calculations are filled automatically. **Clear** restores defaults and recalculates results. CSV, FDF and XFDF imports apply the same checks to each changed input and skip incoming calculated totals. The import report lists rejected entries.

If a field has an unsupported rule, Ashina marks it unavailable. An unsupported calculation, a failed calculation or a formatting error cancels the affected edit. Check the field names and calculation order in the original form if totals are unexpected. Circular formulas are evaluated once in order, without iteration.

## Example invoice

A PDF author might put the following rules on three fields. Each comment identifies a separate field event. The examples use the [Acrobat field event model](https://opensource.adobe.com/dc-acrobat-sdk-docs/library/jsapiref/JS_API_AcroJS.html).

```js
// Quantity — Validate
var q = Number(event.value);
event.rc = isFinite(q) && q >= 1 && q <= 100 && Math.floor(q) === q;

// UnitPrice — Keystroke
AFNumber_Keystroke(2, 0, 0, 0, "", true);

// Subtotal — Calculate
event.value = this.getField("Quantity").value * this.getField("UnitPrice").value;

// Subtotal — Format
AFNumber_Format(2, 0, 0, 0, "$", true);
```

Entering **4** and **1,250.00** yields **$5,000.00**. Entering **0** for quantity leaves the previous amount in place. For a percentage field, **20%** or **0.2** represents the same fraction.

## Compatibility and limits

The interpreter accepts a subset of JavaScript expressions and statements used in field actions. There is no general-purpose JavaScript console. Ashina's separate [Rhai automations](automations.md) can fill fields, but a PDF rule cannot call an automation.

- Rules can read eligible visible field values in the current form through `this.getField(name)` or `getField(name)`, using `.value`, `.valueAsString` and `.name`. Hidden-only, password, file-select, signature and image fields are excluded. A missing or unavailable field returns `null`.
- A rule can assign its own `event.value`, `event.rc` and local variables. Supported syntax includes arithmetic, comparisons, short-circuit logic, conditionals, local declarations, literal field-name lists and simple regular expression literals with `.test()`. Use semicolons between statements.
- Common helpers include `AFSimple_Calculate` (SUM, PRD, AVG, MIN, MAX), `AFRange_Validate`, `AFNumber_Format`, `AFNumber_Keystroke`, `AFPercent_Format`, `AFPercent_Keystroke`, `AFDate_FormatEx` and `AFDate_KeystrokeEx`. Dates use Ashina's supported day, month and year patterns. Number helpers support separators, currency placement and negative parentheses. Color changes are unsupported.
- `AFMakeNumber` reads a numeric prefix with a decimal point or comma. For example, `AFMakeNumber("302,80")` yields `302.8`. This conversion is specific to the helper. For grouped thousands, use the form’s number format.
- `AFSpecial_Keystroke` and `AFSpecial_Format` handle the standard US masks for ZIP (0), ZIP+4 (1), seven- or ten-digit telephone (2) and Social Security number (3). Enter digits alone or the complete formatted spelling. The display mask preserves leading zeros. Custom masks remain unsupported.
- Selected scalar operations include `Number`, `String`, `parseFloat`, decimal `parseInt`, `isFinite`, `isNaN`, common `Math` functions, `toFixed`, case conversion, `trim` and single-number `util.printf` patterns such as `%.2f`.
- The Rust interpreter has no file, network, clipboard, application, print, submission or operating-system APIs. It cannot run document-open, page or button JavaScript. Validation calls to `app.alert` are suppressed. There are no loops, user-defined functions, dynamic evaluation, persistent globals, arbitrary property access or direct writes to another field.
- Limits include 8 KiB of decoded source per event, 512 field event bindings, 128 compilation attempts and 128 KiB of decoded source per form, 1,024 tokens per event, bounded nesting, 8 KiB per script value, and a shared budget of 16,384 evaluation steps and 2 MiB of processed value data per edit. Each binding counts toward the byte limit. Identical rules share a parsed program within one form. Failed parses count toward the compilation limit. Each edit can refresh at most 256 scripted widgets. Unsupported syntax fails closed.

Saving a filled PDF preserves its embedded rules. Another PDF viewer may support more actions. Review calculated values before signing or sharing the document.

## Viewing XFA forms

Open a PDF in **Read** or **Forms**. An XFA file shows a **View only** indicator. The original PDF stays unchanged, including when a hybrid file also contains AcroForm fields.

- **PDF pages** shows the original pages and embedded appearances. This is the default for fixed forms.
- **Text view** displays available template text, labels and saved values in reading order, including supported repeating records. It opens automatically for supported dynamic forms and may differ from the original page layout.
- XFA scripts and FormCalc do not run. Conditional sections, calculations, graphics and advanced data bindings may be missing. If the template cannot be read, Ashina keeps the PDF pages available. For a complete layout, printing or filling, use an XFA-capable reader. Printing in Ashina uses the underlying PDF pages, which may only contain a placeholder.

The ordinary AcroForm tools and supported JavaScript rules remain available for standard PDF forms.

### Developer checks

Run `cargo test --locked --test xfa` for generated samples and `cargo test --locked --bin ashina xfa::tests` for the desktop switch between views. The optional `public_xfa_previews` test uses the five blank IRS forms from the form compatibility corpus in `ASHINA_FORM_CORPUS` and three [PDF.js fixtures](https://github.com/mozilla/pdf.js/tree/master/test/pdfs) in `ASHINA_XFA_CORPUS` (`xfa_without_dr_fonts.pdf`, `xfa_issue22023.pdf`, `xfa_issue14315.pdf`). Run it with `cargo test --locked --test xfa public_xfa_previews -- --ignored`.
