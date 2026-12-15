import Foundation
import KannaIOS

enum Rust {
    static func take(_ pointer: UnsafeMutablePointer<CChar>?) throws -> Data {
        guard let pointer else { throw Refused(code: "failed", message: "no reply") }
        defer { kanna_phone_free(pointer) }
        let data = Data(String(cString: pointer).utf8)
        if let reply = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any], reply["id"] == nil, let error = reply["error"] as? [String: Any] {
            throw Refused(code: (error["code"] as? String) ?? "failed", message: (error["message"] as? String) ?? "failed")
        }
        return data
    }

    static func object(_ data: Data) -> [String: Any] {
        ((try? JSONSerialization.jsonObject(with: data)) as? [String: Any]) ?? [:]
    }

    static func text(_ value: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: value) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    static func start(secret: String) throws -> [String: Any] {
        try object(secret.withCString { try take(kanna_phone_start($0)) })
    }

    static func join(_ offer: String) throws -> [String: Any] {
        try object(offer.withCString { try take(kanna_phone_join($0)) })
    }

    static func open(_ request: String) throws -> [String: Any] {
        try object(request.withCString { try take(kanna_phone_open($0)) })
    }

    static func cloud(_ request: String) throws -> [String: Any] {
        try object(request.withCString { try take(kanna_phone_cloud($0)) })
    }

    static func cloudMachines(_ request: String) throws -> [String: Any] {
        try object(request.withCString { try take(kanna_phone_cloud_machines($0)) })
    }

    static func write(_ stream: UInt64, _ line: String) throws {
        _ = try line.withCString { try take(kanna_phone_write(stream, $0)) }
    }

    static func highlight(file: String, text: String) -> [TextSpan] {
        guard let data = try? file.withCString({ file in try text.withCString { try take(kanna_phone_highlight(file, $0)) } }) else { return [] }
        return (object(data)["spans"] as? [[String: Any]] ?? []).compactMap {
            guard let start = $0["start"] as? Int, let end = $0["end"] as? Int, let capture = $0["capture"] as? String else { return nil }
            return TextSpan(start: start, end: end, capture: capture)
        }
    }

    static func drawing(_ source: String) -> DrawingScene? {
        guard let data = try? source.withCString({ try take(kanna_phone_drawing($0)) }), let raw = object(data)["drawing"], !(raw is NSNull), let body = try? JSONSerialization.data(withJSONObject: raw) else { return nil }
        return try? JSONDecoder().decode(DrawingScene.self, from: body)
    }

    static func read(_ stream: UInt64) throws -> Data {
        try take(kanna_phone_read(stream))
    }

    static func path(_ key: String) -> [String: Any] {
        ((try? key.withCString { try take(kanna_phone_path($0)) }).map(object) ?? [:])["path"] as? [String: Any] ?? [:]
    }

    static func link(_ state: LinkState?, _ event: LinkEvent) -> LinkState? {
        let held = state.flatMap { try? JSONEncoder().encode(Wire(state: $0)) }.map { String(decoding: $0, as: UTF8.self) }
        let event = text(event.wire)
        let reply: Data?
        if let held {
            reply = try? held.withCString { state in try event.withCString { try take(kanna_phone_link(state, $0)) } }
        } else {
            reply = try? event.withCString { try take(kanna_phone_link(nil, $0)) }
        }
        return reply.flatMap { try? JSONDecoder().decode(LinkState.self, from: $0) }
    }

    private struct Wire: Encodable {
        let state: LinkState

        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: Key.self)
            try c.encode(state.state, forKey: .state)
            try c.encodeIfPresent(state.path, forKey: .path)
            try c.encodeIfPresent(state.why, forKey: .why)
            try c.encode(UInt64(state.since), forKey: .since)
            try c.encodeIfPresent(state.until.map(UInt64.init), forKey: .until)
            try c.encodeIfPresent(state.seen.map(UInt64.init), forKey: .seen)
        }

        enum Key: String, CodingKey { case state, path, why, since, until, seen }
    }

    static func instance(_ key: String) -> String? {
        (try? key.withCString { try take(kanna_phone_instance($0)) }).map(object)?["instance"] as? String
    }

    static func key(secret: String) -> String? {
        (try? secret.withCString { try take(kanna_phone_key($0)) }).map(object)?["key"] as? String
    }

    static func networkChanged() {
        kanna_phone_network_changed()
    }

    static func forget(_ key: String) {
        key.withCString { kanna_phone_forget($0) }
    }

    static func stop() {
        kanna_phone_stop()
    }
}
