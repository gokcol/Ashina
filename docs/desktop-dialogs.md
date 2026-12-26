# Desktop dialog checks

Ashina uses two kinds of in-app windows. A utility window can stay open while you work. A modal dialog asks you to finish a task or make a decision first. Both need a reachable X and a keyboard way out. The operating system provides the main window controls and native file and printer pickers.

| Task | Expected controls | What dismissal does |
| --- | --- | --- |
| Change an immediate preference | X or Escape in Settings | Keeps preferences already applied |
| Read a message | X or Escape, with Close or OK for an acknowledgement | Dismisses the message |
| Edit a draft | Save, Apply or a specific action alongside Cancel | X, Escape and Cancel leave the draft unapplied. A click outside the editor should preserve work in progress. |
| Edit Document Properties | Close until an edit, then Apply and Cancel | Apply updates the open PDF and supports Undo. Saving the PDF writes it to disk. |
| Confirm a destructive action | A named action such as Delete, plus Cancel | X and Escape cancel. An unqualified Enter must be safe. |
| Preview or run a job | A named action such as Print or a progress control such as Cancel recognition | Closing a preview should never start the job. During recognition, closing requests cancellation. |

Keep the action row visible when the body needs to scroll. Escape should reach the active popup or frontmost dialog before the window underneath. A nested prompt should return to its parent. A failed save in My Details should leave the user's entries available for a retry.

## Repeat the checks

Run from the repository root.

```sh
cargo test --locked --bin ashina -- dialogs:: artwork_dialog_footers repeat_dialog_ print_preview_requires
```

The [dialog cases](../src/desktop/tests/dialogs.rs) open each view with a test profile and synthetic data. They check control positions, send mouse and touch events to the X at 720 × 480, and send Escape at 1100 × 760. They also exercise dismissal buttons and check that cancelling leaves the document unchanged. The properties test types a title, exercises the buttons, reads the PDF metadata and verifies Undo.

The [Repeat on Pages tests](../src/desktop/workbench.rs) use a multi-page fixture. The [Windows print preview test](../src/desktop/print/preview.rs) supplies oversized content to the real preview frame and checks the requested action without sending anything to a printer.

When adding a dialog, include its opening action, expected buttons and any special dismissal outcome in the cases. For platform verification, check the host window and native pickers on the device, including keyboard focus after dismissal and display scaling.
