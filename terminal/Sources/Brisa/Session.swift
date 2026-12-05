import Foundation

indirect enum LayoutNode: Codable {
    case pane(directory: String?, fontSize: Double? = nil, scrollback: String? = nil)
    case split(sideBySide: Bool, children: [LayoutNode], ratios: [Double]? = nil)
}

struct SessionWindow: Codable {
    var frame: String
    var tabs: [LayoutNode]
    var selectedTab: Int
    var tabNames: [String?]?
    var tabColors: [String?]?
    var tabProfiles: [String?]?
}

struct Session: Codable {
    var windows: [SessionWindow]

    static let fileURL = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Brisa/session.json")

    static func load() -> Session? {
        guard let data = try? Data(contentsOf: fileURL) else { return nil }
        return try? JSONDecoder().decode(Session.self, from: data)
    }

    func save() {
        guard let data = try? JSONEncoder().encode(self) else { return }
        try? FileManager.default.createDirectory(
            at: Session.fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try? data.write(to: Session.fileURL, options: .atomic)
    }
}
