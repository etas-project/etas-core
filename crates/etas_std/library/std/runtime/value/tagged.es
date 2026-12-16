module std.runtime.value;

import std.json.JsonValue;


// Decimal JSON elements including the delimiter between adjacent bytes.
let BYTE_ELEMENTS: Array<string> = [
    "0,", "1,", "2,", "3,", "4,", "5,", "6,", "7,", "8,", "9,", "10,", "11,",
    "12,", "13,", "14,", "15,", "16,", "17,", "18,", "19,", "20,", "21,", "22,", "23,",
    "24,", "25,", "26,", "27,", "28,", "29,", "30,", "31,", "32,", "33,", "34,", "35,",
    "36,", "37,", "38,", "39,", "40,", "41,", "42,", "43,", "44,", "45,", "46,", "47,",
    "48,", "49,", "50,", "51,", "52,", "53,", "54,", "55,", "56,", "57,", "58,", "59,",
    "60,", "61,", "62,", "63,", "64,", "65,", "66,", "67,", "68,", "69,", "70,", "71,",
    "72,", "73,", "74,", "75,", "76,", "77,", "78,", "79,", "80,", "81,", "82,", "83,",
    "84,", "85,", "86,", "87,", "88,", "89,", "90,", "91,", "92,", "93,", "94,", "95,",
    "96,", "97,", "98,", "99,", "100,", "101,", "102,", "103,", "104,", "105,", "106,", "107,",
    "108,", "109,", "110,", "111,", "112,", "113,", "114,", "115,", "116,", "117,", "118,", "119,",
    "120,", "121,", "122,", "123,", "124,", "125,", "126,", "127,", "128,", "129,", "130,", "131,",
    "132,", "133,", "134,", "135,", "136,", "137,", "138,", "139,", "140,", "141,", "142,", "143,",
    "144,", "145,", "146,", "147,", "148,", "149,", "150,", "151,", "152,", "153,", "154,", "155,",
    "156,", "157,", "158,", "159,", "160,", "161,", "162,", "163,", "164,", "165,", "166,", "167,",
    "168,", "169,", "170,", "171,", "172,", "173,", "174,", "175,", "176,", "177,", "178,", "179,",
    "180,", "181,", "182,", "183,", "184,", "185,", "186,", "187,", "188,", "189,", "190,", "191,",
    "192,", "193,", "194,", "195,", "196,", "197,", "198,", "199,", "200,", "201,", "202,", "203,",
    "204,", "205,", "206,", "207,", "208,", "209,", "210,", "211,", "212,", "213,", "214,", "215,",
    "216,", "217,", "218,", "219,", "220,", "221,", "222,", "223,", "224,", "225,", "226,", "227,",
    "228,", "229,", "230,", "231,", "232,", "233,", "234,", "235,", "236,", "237,", "238,", "239,",
    "240,", "241,", "242,", "243,", "244,", "245,", "246,", "247,", "248,", "249,", "250,", "251,",
    "252,", "253,", "254,", "255,",
];

type TaggedWriter = { private output: string, private maximum: usize };

impl TaggedWriter {
    flow raw(var self, text: string) -> unit ![Error<DataError>] {
        if text.length > self.maximum - self.output.length {
            perform Error::raise<DataError>(DataError { code= "budget_exceeded", message= "stored value exceeds codec limits" });
        }
        self.output = self.output + text;
    }

    flow quote(var self, value: string) -> unit ![Error<DataError>] {
        let input = value.utf8;
        let remaining = self.maximum - self.output.length;
        if remaining < 2 || input.length > remaining - 2 {
            perform Error::raise<DataError>(DataError { code= "budget_exceeded", message= "stored value exceeds codec limits" });
        }
        var start: usize = 0;
        var offset: usize = 0;
        while offset < input.length {
            let byte = input[offset]?.unwrap();
            if byte < 32 || byte == 34 || byte == 92 {
                if start == 0 { self.raw("\""); }
                if start < offset {
                    self.raw(std.codec.text.utf8_decode(input[start, offset)?.unwrap(), std.codec.text.Strict).unwrap());
                }
                self.raw(match byte.bits {
                    34 => "\\\"", 92 => "\\\\", 8 => "\\b", 12 => "\\f",
                    10 => "\\n", 13 => "\\r", 9 => "\\t",
                    _ => {
                        let high = std.text.char_get("0123456789abcdef", byte.bits / 16).unwrap();
                        let low = std.text.char_get("0123456789abcdef", byte.bits % 16).unwrap();
                        "\\u00" + std.text.from_char(high) + std.text.from_char(low)
                    },
                });
                start = offset + 1;
            }
            offset = offset + 1;
        }
        if start == 0 { self.raw("\"" + value + "\""); }
        else {
            if start < input.length {
                self.raw(std.codec.text.utf8_decode(input[start, input.length)?.unwrap(), std.codec.text.Strict).unwrap());
            }
            self.raw("\"");
        }
    }

    flow number(var self, value: f64) -> unit ![Error<DataError>] {
        match std.json.stringify(JsonValue::Number(value)) {
            Ok(text) => self.raw(text),
            Err(_) => perform Error::raise<DataError>(DataError { code= "schema_mismatch", message= "non-finite host float cannot be stored" }),
        };
    }

    flow scalar_header(var self, kind: string) -> unit ![Error<DataError>] {
        self.raw("{\"kind\":\"" + kind + "\",\"value\":");
    }

    flow sequence(var self, values: Array<Data>) -> unit ![Error<DataError>] {
        self.raw("[");
        var separator = "";
        for value in values {
            self.raw(separator);
            self.value(value);
            separator = ",";
        }
        self.raw("]");
    }

    flow value(var self, value: Data) -> unit ![Error<DataError>] {
        match value {
            Data::Unit => self.raw("{\"kind\":\"unit\"}"),
            Data::Bool(value) => {
                self.scalar_header("bool");
                self.raw(if value { "true" } else { "false" });
                self.raw("}");
            },
            Data::Int(value) => {
                self.scalar_header("int"); self.quote(std.text.from_i128(value)); self.raw("}");
            },
            Data::UInt(value) => {
                self.scalar_header("uint"); self.quote(std.text.from_u128(value)); self.raw("}");
            },
            Data::Float(value) => {
                self.scalar_header("float"); self.number(value); self.raw("}");
            },
            Data::String(value) => {
                self.scalar_header("string"); self.quote(value); self.raw("}");
            },
            Data::Bytes(value) => {
                self.raw("{\"kind\":\"bytes\",\"value\":[");
                if value.length > 0 {
                    let elements = BYTE_ELEMENTS;
                    let last = value.length - 1;
                    var index: usize = 0;
                    while last - index >= 4 {
                        self.raw(elements[value[index]?.unwrap()]?.unwrap()
                            + elements[value[index + 1]?.unwrap()]?.unwrap()
                            + elements[value[index + 2]?.unwrap()]?.unwrap()
                            + elements[value[index + 3]?.unwrap()]?.unwrap());
                        index = index + 4;
                    }
                    while index < last {
                        self.raw(elements[value[index]?.unwrap()]?.unwrap());
                        index = index + 1;
                    }
                    self.raw(std.text.from_u8(value[last]?.unwrap()));
                }
                self.raw("]}");
            },
            Data::List(values) => {
                self.raw("{\"items\":"); self.sequence(values); self.raw(",\"kind\":\"list\"}");
            },
            Data::Map(entries) => {
                self.raw("{\"entries\":[");
                var separator = "";
                for (key, value) in entries {
                    self.raw(separator); self.raw("{\"key\":"); self.value(key);
                    self.raw(",\"value\":"); self.value(value); self.raw("}"); separator = ",";
                }
                self.raw("],\"kind\":\"map\"}");
            },
            Data::Record(fields) => {
                self.raw("{\"fields\":[");
                var seen: std.collections.OrderedSet<string> = std.collections.OrderedSet::new();
                var separator = "";
                for (name, value) in fields {
                    if seen.contains(name) {
                        perform Error::raise<DataError>(DataError { code= "schema_mismatch", message= "duplicate stored record field" });
                    }
                    seen = seen.insert(name);
                    self.raw(separator); self.raw("{\"name\":"); self.quote(name);
                    self.raw(",\"value\":"); self.value(value); self.raw("}"); separator = ",";
                }
                self.raw("],\"kind\":\"record\"}");
            },
            Data::Variant(name, fields) => {
                self.raw("{\"fields\":"); self.sequence(fields);
                self.raw(",\"kind\":\"variant\",\"name\":"); self.quote(name); self.raw("}");
            },
            Data::Json(value) => {
                self.scalar_header("json"); self.json(value); self.raw("}");
            },
        };
    }

    flow json(var self, value: JsonValue) -> unit ![Error<DataError>] {
        match value {
            JsonValue::Null => self.raw("null"),
            JsonValue::Bool(value) => self.raw(if value { "true" } else { "false" }),
            JsonValue::Number(value) => self.number(value),
            JsonValue::String(value) => self.quote(value),
            JsonValue::Array(values) => {
                self.raw("["); var separator = "";
                for value in values {
                    self.raw(separator); self.json(value); separator = ",";
                }
                self.raw("]");
            },
            JsonValue::Object(fields) => {
                var ordered: std.collections.OrderedMap<string, JsonValue> = std.collections.OrderedMap::new();
                for (name, value) in fields {
                    ordered = ordered.insert(name, value);
                }
                self.raw("{"); var separator = "";
                for (name, value) in ordered.iter() {
                    self.raw(separator); self.quote(name); self.raw(":"); self.json(value); separator = ",";
                }
                self.raw("}");
            },
        };
    }


}
