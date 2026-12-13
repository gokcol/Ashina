"""Compare public blank PDFs to the saved output of tests/form_compatibility.rs.

Requires Poppler (pdftoppm, pdftotext), pypdf and Pillow. Never runs PDF actions.
"""
import argparse
import io
import math
import subprocess
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw
from pypdf import PdfReader


# Widgets expected to be regenerated. The two zero products may be redrawn
# even though their logical values have not changed.
CASES = {
    "regular-invoice": {
        "supplier": "Müller & Co.", "customer": "Çağrı", "quantity_1": "4",
        "rate_1": "75", "total": "300",
    },
    "it2104_fill_in": {"line 3": "45.25", "Date": "02-29-2024"},
    "it201_2025_fill_in": {"TP_DOB": "02292000", "Line2": "12345"},
    "issue17540": {"f1": "3", "f1calc": "0.900", "f2calc": "0.333"},
    "issue18536": {"Text1": "123", "Text3": "0", "Text6": "0", "Text8": "123"},
    "bug1889122": {"Text2": "01234"},
    "bug1918115": {"Text5": "7", "Text6": 21.196, "Text7": 323.996},
}
DISPLAY = {
    "regular-invoice": ["Müller & Co.", "Çağrı"],
    "it2104_fill_in": ["02-29-2024", "45.25"],
    "it201_2025_fill_in": ["02292000", "12345"],
    "issue17540": ["0.900", "0.333"],
    "issue18536": ["123"],
    "bug1889122": ["01234"],
    "bug1918115": ["21,20", "324,00"],
}


def render(path, page):
    data = subprocess.check_output(
        ["pdftoppm", "-singlefile", "-f", str(page), "-cropbox", "-r", "144",
         "-png", str(path)], timeout=30
    )
    return Image.open(io.BytesIO(data)).convert("RGB")


def widgets(page):
    for ref in page.get("/Annots", []):
        widget = ref.get_object()
        if widget.get("/Subtype") == "/Widget":
            owner = widget.get("/Parent", widget).get_object()
            yield owner.get("/T"), owner, widget


def check(source, output, name, edited):
    src = source / f"{name}.pdf"
    dst = output / src.name
    before, after = PdfReader(src), PdfReader(dst)
    original, fields = before.get_fields(), after.get_fields()
    assert fields.keys() == original.keys(), f"{name}: field tree changed"
    for key, field in fields.items():
        expected = edited.get(key, original[key].get("/V"))
        value = field.get("/V")
        if key in edited and isinstance(expected, float):
            assert math.isclose(float(value), expected, rel_tol=0, abs_tol=1e-10), (name, key)
        else:
            assert value == expected, (name, key, value, expected)
    text = subprocess.check_output(
        ["pdftotext", "-layout", "-enc", "UTF-8", str(dst), "-"], timeout=30
    ).decode()
    for label in DISPLAY[name]:
        assert label in text, f"{name}: missing display value {label}"
    seen = set()
    for n, (old, new) in enumerate(zip(before.pages, after.pages, strict=True), 1):
        assert old.cropbox == new.cropbox and old.rotation == new.rotation == 0
        a, b = render(src, n), render(dst, n)
        assert a.size == b.size
        diff = ImageChops.difference(a, b)
        draw = ImageDraw.Draw(diff)
        for (old_key, _, original_widget), (key, owner, widget) in zip(
            widgets(old), widgets(new), strict=True
        ):
            assert old_key == key and original_widget["/Rect"] == widget["/Rect"], (
                name, n, "widget name, order or position changed", key
            )
            if key not in edited:
                continue
            assert widget.get("/V", owner.get("/V")) == fields[key].get("/V"), (name, key)
            assert widget["/AP"]["/N"].get_data(), (name, key)
            seen.add(key)
            x0, y0, x1, y1 = map(float, widget["/Rect"])
            # CropBox origin need not be (0, 0). Allow one pixel of antialiasing.
            x, y = float(new.cropbox.left), float(new.cropbox.top)
            bounds = (math.floor(2*(x0-x))-1, math.floor(2*(y-y1))-1,
                      math.ceil(2*(x1-x))+1, math.ceil(2*(y-y0))+1)
            if fields[key].get("/V") != original[key].get("/V"):
                assert ImageChops.difference(a.crop(bounds), b.crop(bounds)).getbbox(), (
                    name, n, key, "no visible change"
                )
            draw.rectangle(bounds, fill="black")
        assert not diff.getbbox(), (name, n, "unrelated pixels changed", diff.getbbox())
    assert seen == edited.keys(), (name, "missing widgets", edited.keys() - seen)
    print(f"{name}: {len(after.pages)} pages, {len(seen)} widgets, no unrelated pixels changed")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O so all assertions are enabled.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    for case, names in CASES.items():
        check(args.source, args.output, case, names)
