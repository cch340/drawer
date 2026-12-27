import Foundation

/// A tiny web server on this Mac only (127.0.0.1), for the browser to come back to after signing
/// in to Google. One request at a time; whoever takes one has to answer it.
final class LocalServer: Sendable {
    let port: UInt16
    private let listener: Int32

    struct Failure: LocalizedError { var errorDescription: String? }

    struct Request: Sendable {
        fileprivate let connection: Int32
        let method: String
        /// The path with its query.
        let target: String
        /// The first line and the headers.
        let head: String
        let body: Data

        func answer(_ status: String, type: String = "text/html; charset=utf-8", _ content: Data) {
            let head = "HTTP/1.1 \(status)\r\nContent-Type: \(type)\r\nContent-Length: \(content.count)\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n"
            let all = Data(head.utf8) + content
            all.withUnsafeBytes { bytes in
                var sent = 0
                while sent < bytes.count {
                    let n = write(connection, bytes.baseAddress! + sent, bytes.count - sent)
                    if n <= 0 { break }
                    sent += n
                }
            }
            close(connection)
        }
    }

    init() throws {
        let listener = socket(AF_INET, SOCK_STREAM, 0)
        guard listener >= 0 else { throw Failure(errorDescription: String(cString: strerror(errno))) }
        _ = fcntl(listener, F_SETFD, FD_CLOEXEC)
        var address = sockaddr_in()
        var size = socklen_t(MemoryLayout<sockaddr_in>.size)
        address.sin_len = UInt8(size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        // Port 0: any that's free.
        let ready = withUnsafeMutablePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { a in
                bind(listener, a, size) == 0 && listen(listener, 8) == 0 && getsockname(listener, a, &size) == 0
            }
        }
        guard ready else {
            let why = String(cString: strerror(errno))
            close(listener)
            throw Failure(errorDescription: why)
        }
        self.listener = listener
        port = UInt16(bigEndian: address.sin_port)
    }

    deinit { close(listener) }

    /// Waits up to `milliseconds` for a request. Blocks: not for the main thread.
    func next(milliseconds: Int32) -> Request? {
        var waiting = pollfd(fd: listener, events: Int16(POLLIN), revents: 0)
        guard poll(&waiting, 1, milliseconds) > 0 else { return nil }
        let connection = accept(listener, nil, nil)
        guard connection >= 0 else { return nil }
        _ = fcntl(connection, F_SETFD, FD_CLOEXEC)
        // A browser that opens a connection and says nothing doesn't keep the real answer waiting.
        var patience = timeval(tv_sec: 2, tv_usec: 0)
        var on: Int32 = 1
        setsockopt(connection, SOL_SOCKET, SO_RCVTIMEO, &patience, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(connection, SOL_SOCKET, SO_SNDTIMEO, &patience, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(connection, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        var got = Data()
        var buffer = [UInt8](repeating: 0, count: 65536)
        let end = Data("\r\n\r\n".utf8)
        while got.count < 32 << 20 {
            if let split = got.range(of: end) {
                let head = String(decoding: got[..<split.lowerBound], as: UTF8.self)
                let length = head.lowercased().components(separatedBy: "\r\n")
                    .first { $0.hasPrefix("content-length:") }.flatMap { Int($0.dropFirst(15).trimmingCharacters(in: .whitespaces)) } ?? 0
                if got.distance(from: split.upperBound, to: got.endIndex) >= length {
                    let line = head.prefix { $0 != "\r\n" }.split(separator: " ")
                    guard line.count >= 2 else { break }
                    return Request(connection: connection, method: String(line[0]), target: String(line[1]), head: head, body: Data(got[split.upperBound...]))
                }
            }
            let n = read(connection, &buffer, buffer.count)
            guard n > 0 else { break }
            got.append(contentsOf: buffer[..<n])
        }
        close(connection)
        return nil
    }
}
