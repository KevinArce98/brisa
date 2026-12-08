import XCTest

final class ShellMessagesTests: XCTestCase {
    private let resources = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .appendingPathComponent("../../Resources")
        .standardizedFileURL

    private func runZsh(_ script: String, language: String) throws -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/zsh")
        process.arguments = ["-f", "-c", script, "zsh", resources.path]
        process.environment = ["BRISA_LANGUAGE": language, "PATH": "/usr/bin:/bin", "HOME": NSTemporaryDirectory()]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = output
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(decoding: data, as: UTF8.self)
    }

    private let script = #"""
        source "$1/zsh/messages.zsh"
        compdef() { :; }
        source "$1/zsh/completion.zsh"
        zstyle -s ':completion:*:warnings' format warning
        print -r -- "warning=$warning"
        source "$1/zsh/images.zsh"
        imgcat
        imgcat /no/such/image.png
        source "$1/zsh/prompt.zsh" 2>/dev/null
        _brisa_git_parse '## HEAD (no branch)'
        print -r -- "branch=$_brisa_git_branch"
        "$1/bin/brisa" --help
        """#

    func testShellMessagesFollowTheAppLanguage() throws {
        let english = try runZsh(script, language: "en")
        XCTAssertTrue(english.contains("warning=%F{red}no matches%f"), english)
        XCTAssertTrue(english.contains("usage: imgcat file.png"), english)
        XCTAssertTrue(english.contains("imgcat: cannot read /no/such/image.png"), english)
        XCTAssertTrue(english.contains("branch=detached HEAD"), english)
        XCTAssertTrue(english.contains("brisa new-window [folder]"), english)

        let spanish = try runZsh(script, language: "es")
        XCTAssertTrue(spanish.contains("warning=%F{red}sin coincidencias%f"), spanish)
        XCTAssertTrue(spanish.contains("uso: imgcat archivo.png"), spanish)
        XCTAssertTrue(spanish.contains("imgcat: no se puede leer /no/such/image.png"), spanish)
        XCTAssertTrue(spanish.contains("branch=HEAD suelto"), spanish)
        XCTAssertTrue(spanish.contains("brisa new-window [carpeta]"), spanish)
    }

    func testCommandLineToolFallsBackToTheLocale() throws {
        let process = Process()
        process.executableURL = resources.appendingPathComponent("bin/brisa")
        process.arguments = ["--help"]
        process.environment = ["LANG": "es_ES.UTF-8", "PATH": "/usr/bin:/bin"]
        let output = Pipe()
        process.standardOutput = output
        try process.run()
        let text = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        process.waitUntilExit()
        XCTAssertTrue(text.contains("ejecuta en una pestaña nueva"), text)
    }
}
