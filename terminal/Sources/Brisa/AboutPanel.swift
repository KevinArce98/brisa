import AppKit

enum AboutPanel {
    static func show() {
        NSApp.activate(ignoringOtherApps: true)
        NSApp.orderFrontStandardAboutPanel(options: [.credits: credits()])
    }

    private static func credits() -> NSAttributedString {
        let html = """
        <html><head><meta charset="utf-8"></head>
        <body style="font-family: -apple-system, sans-serif; font-size: 11px; text-align: center;">
        <p>\(localized("Terminal ligera para macOS. Gratis.", "Lightweight terminal for macOS. Free."))</p>
        <p><b>\(localized("Hecha con", "Made with"))</b><br>
        SwiftTerm &#8212; MIT<br>
        zsh-autosuggestions &#8212; MIT<br>
        zsh-syntax-highlighting &#8212; BSD 3-Clause<br>
        DM Mono &#8212; SIL OFL 1.1</p>
        <p>\(localized("Licencias completas en", "Full licenses in"))<br>Contents/Resources/licenses</p>
        </body></html>
        """
        let attributed = NSMutableAttributedString(
            html: Data(html.utf8),
            options: [.characterEncoding: String.Encoding.utf8.rawValue],
            documentAttributes: nil
        ) ?? NSMutableAttributedString(string: "")
        attributed.addAttribute(
            .foregroundColor,
            value: NSColor.labelColor,
            range: NSRange(location: 0, length: attributed.length)
        )
        return attributed
    }
}
