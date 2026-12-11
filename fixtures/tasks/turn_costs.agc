def work(kind: String, text: String, twin: String, items: List[Int], encoded: String, array_text: String, big_json: JSON.Value) -> Void
  case kind
    "sort_by" ->
      _sorted = List.repeat(1, 400).sort_by { |item| item }
    "sort" ->
      _sorted = items.sort
    "list_builder" ->
      _list = List.repeat(1, 2_000)
    "list_concat" ->
      _list = items + items
    "string_builder" ->
      _string = "a" * 128_000
    "string_search" ->
      _found = text.include?("z")
      _again = text.include?("z")
    "concat" ->
      _string = text + text
    "inspect" ->
      _string = text.inspect
      _again = text.inspect
    "equality" ->
      _same = (text == twin)
      _again = (text == twin)
    "map" ->
      _map = {(text): 1}.put(twin, 2)
    "map_values" ->
      _values = {(text): 1}.values
    "to_text" ->
      _string = text_list(text).to_s
    "deep_equality" ->
      other = List.repeat(1, 600)
      _same = items == other
      _again = items == other
      _third = items == other
    "json_parse" ->
      _json = JSON.parse(encoded)
    "json_parse_array" ->
      _json = JSON.parse(array_text)
    "json_encode" ->
      _json = JSON.encode(text_list(text))
    "json_from" ->
      _json = JSON.from(List.repeat(1, 1_100))
    "nested_json" ->
      puts([big_json])
    "callback" ->
      List.repeat(1, 1_001).each { |_item| }
    _ ->
      _size = items.size
  end

  puts(kind)
end

def text_list(text: String) -> List[String]
  return [text, text, text]
end

def main() -> Void
  text = "a" * 65_536
  twin = "a" * 65_536
  items = List.repeat(1, 600)
  encoded = " " * 128_000 + "[]"
  array_text = "[" + ("1," * 2_000) + "0]"
  big_json = JSON.from(List.repeat(1, 35_000))
  kinds = [
    "sort_by", "sort", "list_builder", "list_concat", "string_builder", "string_search", "concat", "inspect",
    "equality", "map", "map_values", "to_text", "deep_equality", "json_parse", "json_parse_array", "json_encode",
    "json_from", "nested_json", "callback", "constant",
  ]
  for kind in kinds
    worker = Task.spawn do
      work(kind, text, twin, items, encoded, array_text, big_json)
    end
    other = Task.spawn do
      puts("other_ran")
    end
    Task.await(worker)
    Task.await(other)
  end
end
