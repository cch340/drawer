// Is this file signed with the key Drawer trusts? Usage: swift check-signature.swift <public key> <signature> <file>
import CryptoKit
import Foundation

let args = CommandLine.arguments
guard args.count == 4,
      let raw = Data(base64Encoded: args[1]), let key = try? Curve25519.Signing.PublicKey(rawRepresentation: raw),
      let signature = Data(base64Encoded: args[2]), let file = FileManager.default.contents(atPath: args[3]),
      key.isValidSignature(signature, for: file) else {
    print("The update key doesn't match SUPublicEDKey in the app's Info.plist: nobody could install this update.")
    exit(1)
}
