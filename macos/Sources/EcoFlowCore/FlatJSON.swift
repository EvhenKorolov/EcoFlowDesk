// Сообщения DELTA 2 в JSON -> плоские ключи вида "pd.soc", "bms_bmsStatus.temp".

import Foundation

public enum FlatJSON {
    /// nil — это не JSON (значит, protobuf).
    public static func decode(_ payload: Data) -> Flat? {
        guard let msg = try? JSONSerialization.jsonObject(with: payload) as? [String: Any] else { return nil }
        return flatten(message: msg)
    }

    public static func flatten(message msg: [String: Any]) -> Flat {
        var out = Flat()
        var body: [String: Any] = msg
        for k in ["params", "data"] {
            if let o = msg[k] as? [String: Any], !o.isEmpty {
                body = o
                break
            }
        }
        if let q = body["quotaMap"] as? [String: Any] { body = q }
        walk(body, prefix: "", out: &out, depth: 0)

        // в части сообщений ключи без приставки, узел указан отдельно
        let byType: [String: String] = [
            "pdStatus": "pd", "invStatus": "inv", "mpptStatus": "mppt", "bmsStatus": "bms_bmsStatus",
            "emsStatus": "bms_emsStatus", "bmsInfo": "bms_bmsInfo", "kitInfo": "bms_kitInfo",
        ]
        let byModule: [Int: String] = [1: "pd", 2: "bms_bmsStatus", 3: "inv", 5: "mppt"]
        let prefix = (msg["typeCode"] as? String).flatMap { byType[$0] }
            ?? (msg["moduleType"] as? NSNumber).flatMap { byModule[$0.intValue] }
        guard let p = prefix else { return out }
        let dotted = out.keys.contains { k in
            guard let dot = k.firstIndex(of: ".") else { return false }
            return k[..<dot] != "cellVol"
        }
        if dotted { return out }
        return Dictionary(uniqueKeysWithValues: out.map { ("\(p).\($0.key)", $0.value) })
    }

    static func walk(_ v: [String: Any], prefix: String, out: inout Flat, depth: Int) {
        for (k, v) in v {
            let key = prefix + k
            switch v {
            case let n as NSNumber:
                out[key] = n.doubleValue
            case let o as [String: Any] where depth < 2:
                walk(o, prefix: key + ".", out: &out, depth: depth + 1)
            case let a as [Any] where k.hasSuffix("cellVol"):
                // напряжения ячеек; в коротких сообщениях вместо них нули
                let nums = a.map { ($0 as? NSNumber)?.doubleValue }
                guard nums.contains(where: { ($0 ?? 0) > 0 }) else { continue }
                for (i, x) in nums.enumerated() {
                    if let x { out["\(key).\(i)"] = x }
                }
            default:
                break
            }
        }
    }
}
