// Bu örnek yalnızca aranabilir metni inceler.
if doc.contains("Denetim") {
    doc.watermark("KONTROL", 20);
    doc.set_title("Denetim raporu");
    print("İnceleme kopyası hazır.");
} else {
    print("Denetim sözcüğü bulunamadı. PDF değişmedi.");
}
