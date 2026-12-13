// Read-only. Select an earlier PDF in Resources for an optional comparison.
let pages = doc.page_count();
let size = doc.file_size();
let fields = doc.field_count();
let bookmarks = doc.bookmark_count();
let links = doc.link_count();
let comments = doc.comment_count();

print(`Pages ${pages} · ${size} bytes`);
print(`Fields ${fields} · Bookmarks ${bookmarks} · Links ${links}`);
print(`Ashina review annotations ${comments}`);

if !doc.has_text() {
    print("No searchable text detected. Try OCR before searching.");
} else {
    let page = doc.find_page("CONFIDENTIAL");
    if page > 0 {
        print(`First CONFIDENTIAL match on page ${page}`);
    }
}
if doc.has_reference() {
    let differences = doc.compare_visual();
    print(`Changed regions ${differences}`);
}
