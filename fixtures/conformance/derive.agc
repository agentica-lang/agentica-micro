import Derive from "std/derive"

struct User
  name: String
  age: Int
  score: Float
  admin: Bool
  nick: Optional[String]
  rank: Optional[Int]
  ratio: Optional[Float]
  flag: Optional[Bool]
end

struct Pair
  left: String
  right: String
end

def show(map: Map[String, String]) -> String = map.keys.map { |name| "#{name}=#{map[name]}" }.join(";")

def decoded(map: Map[String, String]) -> String
  found: Result[User] = Derive.from_map(map)
  return "error: #{found.message}" if !found.ok?

  "ok: #{Derive.key(found.unwrap!)}"
end

def main() -> Void
  ann = User(
    name: "ann",
    age: 41,
    score: 1.5,
    admin: true,
    nick: some("an"),
    rank: none,
    ratio: some(1.0e16),
    flag: none,
  )

  bo = User(
    name: "ñandú|x",
    age: -3,
    score: -0.0,
    admin: false,
    nick: none,
    rank: some(7),
    ratio: none,
    flag: some(false),
  )

  puts(show(Derive.to_map(ann)))
  puts(show(Derive.to_map(bo)))
  puts(Derive.key(ann))
  puts(Derive.key(bo))
  puts(decoded(Derive.to_map(ann)))
  puts(decoded(Derive.to_map(bo)))
  puts(decoded({"name": "c", "age": "2", "score": "0.25", "admin": "false", "extra": "x"}))
  puts(decoded({"age": "2", "score": "0.25", "admin": "false"}))
  puts(decoded({"name": "c", "age": "two", "score": "0.25", "admin": "false"}))
  puts(decoded({"name": "c", "age": "2", "score": "0.25", "admin": "yes"}))
  puts(decoded({"name": "c", "age": "2", "score": "0.25", "admin": "true", "rank": "x"}))
  puts(decoded({"name": "c", "age": "2", "score": "x", "admin": "true"}))
  puts(decoded({"name": "c", "age": "2", "score": "1e+16", "admin": "true", "ratio": "x"}))
  puts(decoded({"name": "c", "age": "2", "score": "0.25", "admin": "true", "ratio": "-2.5e-7", "flag": "maybe"}))
  puts(
    decoded({"name": "c", "age": "+2", "score": "1E3", "admin": "true", "ratio": "123456789012345.0", "flag": "true"}),
  )

  puts(Derive.key(Pair(left: "a|b", right: "c")))
  puts(Derive.key(Pair(left: "a", right: "b|c")))
  puts(Derive.key(Pair(left: "1:a", right: "")))
  puts(Derive.key(Pair(left: "", right: "1:a")))
end
