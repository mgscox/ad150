import Foundation
import NetworkExtension

/// macOS runs this as root, for every user of the Mac.
@main enum Main {
    static func main() {
        autoreleasepool {
            Reception.shared.open()
            NEProvider.startSystemExtensionMode()
        }
        dispatchMain()
    }
}
