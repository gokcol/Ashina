// CryptoKit verifier for verify-macos-update.py. Inputs are public release data.
import CryptoKit
import Foundation

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

let args = CommandLine.arguments
guard args.count == 6,
      let publicKey = Data(base64Encoded: args[1]),
      let key = try? Curve25519.Signing.PublicKey(rawRepresentation: publicKey),
      let feedSignature = Data(base64Encoded: args[2]),
      let dmgSignature = Data(base64Encoded: args[3]),
      let length = Int(args[5]) else {
    fail("Invalid update verification arguments")
}

let feed = FileHandle.standardInput.readDataToEndOfFile()
guard key.isValidSignature(feedSignature, for: feed) else {
    fail("Invalid Sparkle feed signature")
}
guard let dmg = try? Data(contentsOf: URL(fileURLWithPath: args[4])), dmg.count == length else {
    fail("Unable to read the declared DMG size")
}
guard key.isValidSignature(dmgSignature, for: dmg) else {
    fail("Invalid Sparkle DMG signature")
}
