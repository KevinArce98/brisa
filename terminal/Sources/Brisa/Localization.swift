import Foundation

enum Language: String, CaseIterable {
    case system, es, en

    var resolved: Language {
        guard self == .system else { return self }
        let preferred = Locale.preferredLanguages.first ?? "en"
        return preferred.hasPrefix("es") ? .es : .en
    }
}

enum Localization {
    nonisolated(unsafe) static var language = Language.system
}

func localized(_ spanish: String, _ english: String) -> String {
    Localization.language.resolved == .es ? spanish : english
}
