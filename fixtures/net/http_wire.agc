def show_bytes(label: String, r: Result[Bytes]) -> Void
  case r
    ok(v) -> puts("#{label}: ok(#{v.to_a})")
    error(e) -> puts("#{label}: error(#{e.kind}, #{e.code}, #{e.message})")
  end
end

def show_str(label: String, r: Result[String]) -> Void
  case r
    ok(v) -> puts("#{label}: ok(#{v})")
    error(e) -> puts("#{label}: error(#{e.kind}, #{e.code}, #{e.message})")
  end
end

def main() -> Void
  show_bytes("enc_utf8", "héllo".encode("utf-8"))
  show_bytes("enc_latin1", "héllo".encode("latin-1"))
  show_bytes("enc_ascii_err", "héllo".encode("ascii"))
  show_bytes("enc_cp1252", "€—".encode("windows-1252"))
  show_bytes("enc_unknown", "a".encode("unknown-99"))
  show_str("dec_utf8", Bytes.decode("héllo".bytes, "utf-8"))
  show_str("dec_utf8_err", Bytes.decode(Bytes.from_list([0xFF]).unwrap!, "utf-8"))
  show_str("dec_latin1", Bytes.decode(Bytes.from_list([0xE9]).unwrap!, "iso-8859-1"))
  show_str("dec_cp1252", Bytes.decode(Bytes.from_list([0x80, 0x93]).unwrap!, "windows-1252"))
  show_str("dec_cp1252_err", Bytes.decode(Bytes.from_list([0x81]).unwrap!, "cp1252"))
  show_str("dec_unknown", Bytes.decode("a".bytes, "unknown\n99"))
end
