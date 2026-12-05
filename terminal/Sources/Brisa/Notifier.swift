import AppKit
import UserNotifications

final class Notifier: NSObject, UNUserNotificationCenterDelegate {
    var onActivate: ((_ paneID: String) -> Void)?
    private static let minimumInterval: TimeInterval = 3
    private var lastNotification = Date.distantPast

    private var center: UNUserNotificationCenter? {
        Bundle.main.bundleIdentifier == nil ? nil : UNUserNotificationCenter.current()
    }

    func start() {
        center?.delegate = self
    }

    func commandFinished(command: String, exitStatus: Int, seconds: Int, paneID: String) {
        guard let center else { return }
        let now = Date()
        guard now.timeIntervalSince(lastNotification) >= Notifier.minimumInterval else { return }
        lastNotification = now
        center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
            guard granted else { return }
            let content = UNMutableNotificationContent()
            content.title = exitStatus == 0 ? localized("Comando terminado", "Command finished") : localized("Comando falló (código \(exitStatus))", "Command failed (code \(exitStatus))")
            content.body = "\(command) · \(Notifier.format(seconds))"
            content.sound = .default
            content.userInfo = ["pane": paneID]
            center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
    }

    func programNotification(title: String, body: String, paneID: String) {
        guard let center else { return }
        let now = Date()
        guard now.timeIntervalSince(lastNotification) >= Notifier.minimumInterval else { return }
        lastNotification = now
        center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
            guard granted else { return }
            let content = UNMutableNotificationContent()
            content.title = title.isEmpty ? "Brisa" : title
            content.body = body
            content.sound = .default
            content.userInfo = ["pane": paneID]
            center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
    }

    private static func format(_ seconds: Int) -> String {
        if seconds >= 3600 { return "\(seconds / 3600)h \(seconds % 3600 / 60)m" }
        if seconds >= 60 { return "\(seconds / 60)m \(seconds % 60)s" }
        return "\(seconds)s"
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .sound])
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let paneID = response.notification.request.content.userInfo["pane"] as? String
        DispatchQueue.main.async { [weak self] in
            if let paneID { self?.onActivate?(paneID) }
        }
        completionHandler()
    }
}
