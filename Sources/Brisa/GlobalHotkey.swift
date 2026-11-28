import AppKit
import Carbon.HIToolbox

final class GlobalHotkey {
    private static let keyCodes: [String: Int] = [
        "space": kVK_Space, "return": kVK_Return, "escape": kVK_Escape, "tab": kVK_Tab, "`": kVK_ANSI_Grave,
        "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F,
        "g": kVK_ANSI_G, "h": kVK_ANSI_H, "i": kVK_ANSI_I, "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L,
        "m": kVK_ANSI_M, "n": kVK_ANSI_N, "o": kVK_ANSI_O, "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R,
        "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U, "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X,
        "y": kVK_ANSI_Y, "z": kVK_ANSI_Z,
        "0": kVK_ANSI_0, "1": kVK_ANSI_1, "2": kVK_ANSI_2, "3": kVK_ANSI_3, "4": kVK_ANSI_4,
        "5": kVK_ANSI_5, "6": kVK_ANSI_6, "7": kVK_ANSI_7, "8": kVK_ANSI_8, "9": kVK_ANSI_9,
    ]

    private var hotKeyReference: EventHotKeyRef?
    private var handlerReference: EventHandlerRef?
    var onPress: (() -> Void)?

    @discardableResult
    func register(chord: String) -> Bool {
        unregister()
        var parts = Chord.normalize(chord).split(separator: "+").map(String.init)
        guard let key = parts.popLast(), let keyCode = GlobalHotkey.keyCodes[key] else { return false }

        var modifiers = 0
        for part in parts {
            switch part {
            case "cmd": modifiers |= cmdKey
            case "opt": modifiers |= optionKey
            case "ctrl": modifiers |= controlKey
            case "shift": modifiers |= shiftKey
            default: break
            }
        }
        guard modifiers != 0 else { return false }

        var eventType = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let context = Unmanaged.passUnretained(self).toOpaque()
        InstallEventHandler(GetApplicationEventTarget(), { _, _, userData in
            guard let userData else { return noErr }
            let hotkey = Unmanaged<GlobalHotkey>.fromOpaque(userData).takeUnretainedValue()
            DispatchQueue.main.async { hotkey.onPress?() }
            return noErr
        }, 1, &eventType, context, &handlerReference)

        let identifier = EventHotKeyID(signature: OSType(0x4252_5341), id: 1)
        let status = RegisterEventHotKey(
            UInt32(keyCode),
            UInt32(modifiers),
            identifier,
            GetApplicationEventTarget(),
            0,
            &hotKeyReference
        )
        return status == noErr
    }

    func unregister() {
        if let hotKeyReference {
            UnregisterEventHotKey(hotKeyReference)
        }
        if let handlerReference {
            RemoveEventHandler(handlerReference)
        }
        hotKeyReference = nil
        handlerReference = nil
    }
}
