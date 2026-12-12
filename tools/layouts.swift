// Writes what a macOS keyboard layout types, key by key, in the form `kit/drive/src/keyboards/*.txt`
// keep it:
//
//   swift tools/layouts.swift com.apple.keylayout.Turkish-QWERTY-PC turkish-q > kit/drive/src/keyboards/turkish-q.txt
//
// One line for each key code (macOS's own numbering of the keys of the main block, 0 to 50), the
// character the key types with nothing held, with shift, with option and with option and shift, as
// hexadecimal code points (`-` where it types none: a dead key waiting for the next one, a control
// character). The layout is asked as AppKit asks it (`UCKeyTranslate`), with dead keys on, so a key
// that makes an accent types nothing until the next one (`-`). Nothing is pressed, and the layout must be one installed
// (System Settings > Keyboard > Input Sources).
import Carbon
import Foundation

let arguments = CommandLine.arguments
guard arguments.count == 3 else {
    FileHandle.standardError.write(Data("usage: swift tools/layouts.swift <input source id> <name>\n".utf8))
    exit(64)
}
let (id, name) = (arguments[1], arguments[2])
let properties = [kTISPropertyInputSourceID as String: id] as CFDictionary
guard let found = TISCreateInputSourceList(properties, true)?.takeRetainedValue() as? [TISInputSource],
    let source = found.first,
    let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
else {
    FileHandle.standardError.write(Data("no installed layout \(id)\n".utf8))
    exit(1)
}
let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data

func typed(_ code: UInt16, _ modifiers: Int) -> String? {
    var dead: UInt32 = 0
    var length = 0
    var characters = [UniChar](repeating: 0, count: 8)
    data.withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
        let layout = buffer.baseAddress!.assumingMemoryBound(to: UCKeyboardLayout.self)
        UCKeyTranslate(
            layout, code, UInt16(kUCKeyActionDown), UInt32((modifiers >> 8) & 0xFF), UInt32(LMGetKbdType()),
            OptionBits(kUCKeyTranslateNoDeadKeysBit), &dead, 8, &length, &characters)
    }
    let text = String(utf16CodeUnits: characters, count: length)
    let scalars = Array(text.unicodeScalars)
    guard scalars.count == 1, scalars[0].value >= 0x20, scalars[0].value != 0x7F else { return nil }
    return String(format: "%04X", scalars[0].value)
}

print("# What the macOS layout \(id) types (\(name)), written by tools/layouts.swift: do not edit.")
print("# code, then with nothing held, shift, option, option and shift: hexadecimal code points, - for none.")
for code in 0...50 {
    let columns = [0, shiftKey, optionKey, optionKey | shiftKey].map { typed(UInt16(code), $0) ?? "-" }
    print("\(code) \(columns.joined(separator: " "))")
}
