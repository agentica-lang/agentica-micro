import HTTP from "std/http"

def show_resp(label: String, r: Result[HTTP.Response]) -> Void
  case r
    ok(resp) ->
      txt = HTTP.text(resp.body, resp.headers).unwrap!
      puts("#{label}: #{resp.status} #{txt}")
    error(e) -> puts("#{label}: error(#{e.kind}, #{e.code})")
  end
end

def main() -> Void
  args = System.args()
  base = args[0]

  if List.size(args) > 1
    show_resp("timeout", HTTP.get_response("#{base}/slow", HTTP.ClientOptions(timeout_ms: 100)))
    return
  end

  show_resp("get", HTTP.get_response("#{base}/get"))
  show_resp("post", HTTP.post_response("#{base}/post", "hello".bytes, [HTTP.Header(name: "X-Custom", value: "abc")]))
  show_resp("chunked", HTTP.get_response("#{base}/chunked"))
  show_resp("no_length", HTTP.get_response("#{base}/no-length"))
  show_resp("error_status", HTTP.get_response("#{base}/status404"))
  case HTTP.get_response("#{base}/redirect")
    ok(resp) -> puts("redirect: #{resp.status} #{HTTP.header_values(resp.headers, "location")}")
    error(e) -> puts("redirect: error(#{e.kind})")
  end

  # Kept connection used twice
  conn = HTTP.start(base).unwrap!
  h1 = HTTP.send_request(conn, "GET", "/keep1", "".bytes, []).unwrap!
  b1 = HTTP.read_body(conn).unwrap!.decode("utf-8").unwrap!
  h2 = HTTP.send_request(conn, "GET", "/keep2", "".bytes, []).unwrap!
  b2 = HTTP.read_body(conn).unwrap!.decode("utf-8").unwrap!
  puts("keep1: #{h1.status} #{b1}")
  puts("keep2: #{h2.status} #{b2}")

  # HEAD on kept connection
  hh = HTTP.send_request(conn, "HEAD", "/head", "".bytes, []).unwrap!
  hb = HTTP.read_body(conn).unwrap!
  puts("head: #{hh.status} len=#{hb.length}")

  # gzip request (raw bytes, no Zlib)
  hg = HTTP.send_request(conn, "GET", "/gzip", "".bytes, [HTTP.Header(name: "Accept-Encoding", value: "gzip")]).unwrap!
  gb = HTTP.read_body(conn).unwrap!
  puts("gzip: #{hg.status} enc=#{HTTP.header_values(hg.headers, "content-encoding")} bytes=#{gb.to_a}")
  HTTP.finish(conn)

  # Bad chunk, early close and timeout
  show_resp("bad_chunk", HTTP.get_response("#{base}/bad-chunk"))
  show_resp("early_close", HTTP.get_response("#{base}/early-close"))
  show_resp("timeout", HTTP.get_response("#{base}/slow", HTTP.ClientOptions(timeout_ms: 100)))
end
