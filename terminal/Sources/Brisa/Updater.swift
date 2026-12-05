import AppKit
import CryptoKit
import Security

struct ReleaseInfo {
    let version: String
    let page: URL?
    let downloadURL: URL?
    let sha256: String?
    let size: Int64?

    var canBeInstalled: Bool { downloadURL != nil && sha256 != nil }

    static func parse(_ fields: [String: Any]) -> ReleaseInfo? {
        guard let rawTag = fields["tag_name"] as? String else { return nil }
        let version = rawTag.hasPrefix("v") ? String(rawTag.dropFirst()) : rawTag
        guard !version.isEmpty, version.count <= 20, version.allSatisfy({ $0.isNumber || $0 == "." }) else { return nil }

        let page = (fields["html_url"] as? String).flatMap(URL.init(string:)).flatMap { url in
            url.scheme == "https" && url.host == "github.com" ? url : nil
        }
        let assets = fields["assets"] as? [[String: Any]] ?? []
        let asset = assets.first { $0["name"] as? String == "Brisa-\(version).dmg" }
        let downloadURL = (asset?["browser_download_url"] as? String).flatMap(URL.init(string:)).flatMap { url in
            url.scheme == "https" && url.host == "github.com" && url.path.hasPrefix("/KevinArce98/brisa/releases/download/") ? url : nil
        }
        let digest = (asset?["digest"] as? String).flatMap { value -> String? in
            guard value.hasPrefix("sha256:") else { return nil }
            let hex = value.dropFirst("sha256:".count).lowercased()
            return hex.count == 64 && hex.allSatisfy(\.isHexDigit) ? hex : nil
        }
        let size = (asset?["size"] as? NSNumber)?.int64Value
        return ReleaseInfo(version: version, page: page, downloadURL: downloadURL, sha256: digest, size: size)
    }
}

final class UpdateChecker {
    private static let releaseURL = URL(string: "https://api.github.com/repos/KevinArce98/brisa/releases/latest")
    private static let releasesPage = URL(string: "https://github.com/KevinArce98/brisa/releases/latest")
    private static let lastCheckKey = "lastUpdateCheck"
    private static let skippedVersionKey = "skippedUpdateVersion"
    private var isChecking = false
    let installer = UpdateInstaller()

    static var currentVersion: String? {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
    }

    static func isNewer(_ candidate: String, than current: String) -> Bool {
        func numbers(_ version: String) -> [Int] {
            version.split(separator: ".").map { Int($0.prefix { $0.isNumber }) ?? 0 }
        }
        let left = numbers(candidate)
        let right = numbers(current)
        for index in 0..<max(left.count, right.count) {
            let a = index < left.count ? left[index] : 0
            let b = index < right.count ? right[index] : 0
            if a != b { return a > b }
        }
        return false
    }

    func checkAutomatically() {
        let lastCheck = UserDefaults.standard.double(forKey: UpdateChecker.lastCheckKey)
        guard Date().timeIntervalSince1970 - lastCheck > 86_400 else { return }
        check(reportsWhenCurrent: false)
    }

    func check(reportsWhenCurrent: Bool) {
        if installer.isBusy {
            installer.showProgress()
            return
        }
        if let staged = installer.stagedVersion {
            installer.offerRestart(version: staged)
            return
        }
        guard !isChecking, let url = UpdateChecker.releaseURL, let current = UpdateChecker.currentVersion else {
            if reportsWhenCurrent {
                UpdateChecker.report(localized("Esta compilación no tiene versión.", "This build has no version."))
            }
            return
        }
        isChecking = true
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("Brisa", forHTTPHeaderField: "User-Agent")
        URLSession(configuration: .ephemeral).dataTask(with: request) { [weak self] data, _, _ in
            let fields = data.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
            let release = fields.flatMap(ReleaseInfo.parse)
            DispatchQueue.main.async {
                guard let self else { return }
                self.isChecking = false
                guard let release else {
                    if reportsWhenCurrent {
                        UpdateChecker.report(localized("No se pudo consultar la última versión.", "Could not check the latest version."))
                    }
                    return
                }
                UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: UpdateChecker.lastCheckKey)
                guard UpdateChecker.isNewer(release.version, than: current) else {
                    if reportsWhenCurrent {
                        UpdateChecker.report(localized("Brisa \(current) es la última versión.", "Brisa \(current) is the latest version."))
                    }
                    return
                }
                let skipped = UserDefaults.standard.string(forKey: UpdateChecker.skippedVersionKey)
                guard reportsWhenCurrent || skipped != release.version else { return }
                self.offer(release, current: current)
            }
        }.resume()
    }

    static func report(_ message: String) {
        let alert = NSAlert()
        alert.messageText = localized("Actualizaciones", "Updates")
        alert.informativeText = message
        alert.runModal()
    }

    static func openReleasesPage(_ release: ReleaseInfo?) {
        if let destination = release?.page ?? releasesPage {
            NSWorkspace.shared.open(destination)
        }
    }

    private func offer(_ release: ReleaseInfo, current: String) {
        let installs = release.canBeInstalled && UpdateInstaller.canInstallInPlace
        let alert = NSAlert()
        alert.messageText = localized("Brisa \(release.version) está disponible", "Brisa \(release.version) is available")
        alert.informativeText = installs
            ? localized(
                "Tienes la versión \(current). Brisa descarga la nueva, comprueba su firma y la instala al reiniciar.",
                "You have version \(current). Brisa downloads the new one, checks its signature and installs it when it restarts."
            )
            : localized("Tienes la versión \(current).", "You have version \(current).")
        alert.addButton(withTitle: installs ? localized("Descargar e instalar", "Download and Install") : localized("Ver descarga", "View Download"))
        alert.addButton(withTitle: localized("Más tarde", "Later"))
        alert.addButton(withTitle: localized("Omitir esta versión", "Skip This Version"))
        switch alert.runModal() {
        case .alertFirstButtonReturn:
            if installs {
                installer.start(release)
            } else {
                UpdateChecker.openReleasesPage(release)
            }
        case .alertThirdButtonReturn:
            UserDefaults.standard.set(release.version, forKey: UpdateChecker.skippedVersionKey)
        default:
            break
        }
    }
}

final class UpdateInstaller: NSObject, URLSessionDownloadDelegate {
    private(set) var stagedVersion: String?
    private var stagedApp: URL?
    private var relaunchesAfterInstall = false
    private var release: ReleaseInfo?
    private var session: URLSession?
    private var workDirectory: URL?
    private var panel: NSPanel?
    private let progressBar = NSProgressIndicator()
    private let statusLabel = NSTextField(labelWithString: "")

    var isBusy: Bool { release != nil }

    static var destination: URL { Bundle.main.bundleURL }

    private static var stagingURL: URL {
        destination.deletingLastPathComponent().appendingPathComponent(".Brisa-update.app")
    }

    static var teamIdentifier: String? {
        var code: SecCode?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code else { return nil }
        var staticCode: SecStaticCode?
        guard SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode else { return nil }
        var information: CFDictionary?
        guard SecCodeCopySigningInformation(staticCode, SecCSFlags(rawValue: kSecCSSigningInformation), &information) == errSecSuccess,
              let fields = information as? [String: Any] else { return nil }
        return fields[kSecCodeInfoTeamIdentifier as String] as? String
    }

    static var canInstallInPlace: Bool {
        guard destination.pathExtension == "app", teamIdentifier != nil else { return false }
        return FileManager.default.isWritableFile(atPath: destination.deletingLastPathComponent().path)
    }

    override init() {
        super.init()
        try? FileManager.default.removeItem(at: UpdateInstaller.stagingURL)
    }

    func start(_ release: ReleaseInfo) {
        guard session == nil, let url = release.downloadURL else { return }
        self.release = release
        let work = FileManager.default.temporaryDirectory.appendingPathComponent("brisa-update-" + UUID().uuidString)
        try? FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        workDirectory = work
        let session = URLSession(configuration: .ephemeral, delegate: self, delegateQueue: .main)
        self.session = session
        showProgress()
        setStatus(localized("Descargando Brisa \(release.version)…", "Downloading Brisa \(release.version)…"), fraction: 0)
        var request = URLRequest(url: url, timeoutInterval: 60)
        request.setValue("Brisa", forHTTPHeaderField: "User-Agent")
        session.downloadTask(with: request).resume()
    }

    func showProgress() {
        if panel == nil {
            panel = makePanel()
        }
        panel?.center()
        NSApp.activate(ignoringOtherApps: true)
        panel?.makeKeyAndOrderFront(nil)
    }

    private func makePanel() -> NSPanel {
        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 380, height: 120),
            styleMask: [.titled],
            backing: .buffered,
            defer: false
        )
        panel.title = localized("Actualizar Brisa", "Update Brisa")
        panel.isReleasedWhenClosed = false
        panel.level = .floating

        let content = NSView(frame: panel.contentRect(forFrameRect: panel.frame))
        statusLabel.frame = NSRect(x: 20, y: 78, width: 340, height: 20)
        statusLabel.lineBreakMode = .byTruncatingTail
        progressBar.frame = NSRect(x: 20, y: 52, width: 340, height: 20)
        progressBar.style = .bar
        progressBar.minValue = 0
        progressBar.maxValue = 1
        progressBar.isIndeterminate = false
        let cancel = NSButton(title: localized("Cancelar", "Cancel"), target: self, action: #selector(cancelFromPanel))
        cancel.frame = NSRect(x: 270, y: 12, width: 96, height: 30)
        cancel.keyEquivalent = "\u{1b}"
        content.addSubview(statusLabel)
        content.addSubview(progressBar)
        content.addSubview(cancel)
        panel.contentView = content
        return panel
    }

    private func setStatus(_ text: String, fraction: Double?) {
        statusLabel.stringValue = text
        if let fraction {
            progressBar.stopAnimation(nil)
            progressBar.isIndeterminate = false
            progressBar.doubleValue = fraction
        } else {
            progressBar.isIndeterminate = true
            progressBar.startAnimation(nil)
        }
    }

    @objc private func cancelFromPanel() {
        cancel()
    }

    private func cancel() {
        session?.invalidateAndCancel()
        session = nil
        cleanUp()
    }

    private func cleanUp() {
        panel?.orderOut(nil)
        if let workDirectory {
            try? FileManager.default.removeItem(at: workDirectory)
        }
        workDirectory = nil
        release = nil
    }

    private func fail(_ reason: String) {
        let failedRelease = release
        session?.invalidateAndCancel()
        session = nil
        cleanUp()
        try? FileManager.default.removeItem(at: UpdateInstaller.stagingURL)
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = localized("No se pudo instalar la actualización", "Could not install the update")
        alert.informativeText = reason
        alert.addButton(withTitle: localized("Ver descarga", "View Download"))
        alert.addButton(withTitle: localized("Cerrar", "Close"))
        if alert.runModal() == .alertFirstButtonReturn {
            UpdateChecker.openReleasesPage(failedRelease)
        }
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        let expected = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : (release?.size ?? 0)
        guard expected > 0 else { return }
        let megabytes = String(format: "%.1f / %.1f MB", Double(totalBytesWritten) / 1_000_000, Double(expected) / 1_000_000)
        setStatus(localized("Descargando… \(megabytes)", "Downloading… \(megabytes)"), fraction: Double(totalBytesWritten) / Double(expected))
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        guard let workDirectory, let release else { return }
        if let response = downloadTask.response as? HTTPURLResponse, response.statusCode != 200 {
            fail(localized("El servidor respondió \(response.statusCode).", "The server answered \(response.statusCode)."))
            return
        }
        let image = workDirectory.appendingPathComponent("Brisa.dmg")
        do {
            try FileManager.default.moveItem(at: location, to: image)
        } catch {
            fail(error.localizedDescription)
            return
        }
        self.session?.finishTasksAndInvalidate()
        self.session = nil
        setStatus(localized("Comprobando la firma…", "Checking the signature…"), fraction: nil)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result = UpdateInstaller.prepare(image: image, release: release, workDirectory: workDirectory)
            DispatchQueue.main.async {
                self?.finishPreparing(result, release: release)
            }
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error, self.session != nil else { return }
        if (error as? URLError)?.code == .cancelled { return }
        fail(error.localizedDescription)
    }

    private func finishPreparing(_ result: Result<URL, UpdateError>, release: ReleaseInfo) {
        guard self.release?.version == release.version else {
            try? FileManager.default.removeItem(at: UpdateInstaller.stagingURL)
            return
        }
        switch result {
        case .failure(let error):
            fail(error.message)
        case .success(let staged):
            cleanUp()
            stagedApp = staged
            stagedVersion = release.version
            offerRestart(version: release.version)
        }
    }

    func offerRestart(version: String) {
        let alert = NSAlert()
        alert.messageText = localized("Brisa \(version) está lista", "Brisa \(version) is ready")
        alert.informativeText = localized(
            "Se instala al reiniciar Brisa. Tus pestañas y carpetas se restauran.",
            "It installs when Brisa restarts. Your tabs and folders are restored."
        )
        alert.addButton(withTitle: localized("Reiniciar ahora", "Restart Now"))
        alert.addButton(withTitle: localized("Al salir", "When I Quit"))
        if alert.runModal() == .alertFirstButtonReturn {
            relaunchesAfterInstall = true
            NSApp.terminate(nil)
            relaunchesAfterInstall = false
        }
    }

    func installIfStaged() {
        guard let stagedApp, FileManager.default.fileExists(atPath: stagedApp.path) else { return }
        let script = """
        pid=$1; new=$2; destination=$3; relaunch=$4
        while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
        old="${destination%/*}/.Brisa-old-$$.app"
        if mv "$destination" "$old"; then
          if mv "$new" "$destination"; then
            rm -rf "$old"
          else
            mv "$old" "$destination"
          fi
        fi
        [ "$relaunch" = 1 ] && open "$destination"
        exit 0
        """
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = [
            "-c", script, "brisa-update",
            String(ProcessInfo.processInfo.processIdentifier),
            stagedApp.path,
            UpdateInstaller.destination.path,
            relaunchesAfterInstall ? "1" : "0",
        ]
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try? process.run()
    }

    struct UpdateError: Error {
        let message: String
    }

    private static func run(_ executable: String, _ arguments: [String]) -> (status: Int32, output: Data) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        do {
            try process.run()
        } catch {
            return (-1, Data())
        }
        let output = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return (process.terminationStatus, output)
    }

    private static func sha256(of file: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try? handle.read(upToCount: 1 << 20), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    private static func signatureIsValid(_ app: URL, team: String) -> Bool {
        var staticCode: SecStaticCode?
        guard SecStaticCodeCreateWithPath(app as CFURL, [], &staticCode) == errSecSuccess, let staticCode else { return false }
        var requirement: SecRequirement?
        let text = "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\"" as CFString
        guard SecRequirementCreateWithString(text, [], &requirement) == errSecSuccess, let requirement else { return false }
        let flags = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate)
        return SecStaticCodeCheckValidity(staticCode, flags, requirement) == errSecSuccess
    }

    private static func prepare(image: URL, release: ReleaseInfo, workDirectory: URL) -> Result<URL, UpdateError> {
        guard let expected = release.sha256, sha256(of: image) == expected else {
            return .failure(UpdateError(message: localized(
                "El archivo descargado no coincide con el checksum publicado.",
                "The downloaded file does not match the published checksum."
            )))
        }
        guard let team = teamIdentifier else {
            return .failure(UpdateError(message: localized("Esta copia de Brisa no está firmada.", "This copy of Brisa is not signed.")))
        }

        let mountPoint = workDirectory.appendingPathComponent("volume")
        let attach = run("/usr/bin/hdiutil", [
            "attach", image.path, "-readonly", "-nobrowse", "-noautoopen", "-mountpoint", mountPoint.path,
        ])
        guard attach.status == 0 else {
            return .failure(UpdateError(message: localized("No se pudo abrir el DMG.", "Could not open the DMG.")))
        }
        defer { _ = run("/usr/bin/hdiutil", ["detach", mountPoint.path, "-quiet", "-force"]) }

        let candidate = mountPoint.appendingPathComponent("Brisa.app")
        let info = NSDictionary(contentsOf: candidate.appendingPathComponent("Contents/Info.plist"))
        guard info?["CFBundleShortVersionString"] as? String == release.version,
              info?["CFBundleIdentifier"] as? String == Bundle.main.bundleIdentifier else {
            return .failure(UpdateError(message: localized(
                "El DMG no contiene la versión esperada de Brisa.",
                "The DMG does not contain the expected version of Brisa."
            )))
        }
        guard signatureIsValid(candidate, team: team) else {
            return .failure(UpdateError(message: localized(
                "La firma de la app descargada no es válida o no es del mismo desarrollador.",
                "The downloaded app's signature is not valid or is not from the same developer."
            )))
        }

        let staging = stagingURL
        try? FileManager.default.removeItem(at: staging)
        guard run("/usr/bin/ditto", [candidate.path, staging.path]).status == 0, signatureIsValid(staging, team: team) else {
            try? FileManager.default.removeItem(at: staging)
            return .failure(UpdateError(message: localized(
                "No se pudo copiar la nueva versión junto a la actual.",
                "Could not copy the new version next to the current one."
            )))
        }
        return .success(staging)
    }
}
