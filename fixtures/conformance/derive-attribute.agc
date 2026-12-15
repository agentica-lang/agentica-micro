import Derive from "std/derive"

@Derive(to_map, key, from_map)
struct User
  name: String
  age: Int
  nick: Optional[String]
end

## A box of any value std/derive supports.
@Derive(key, to_map, from_map)
struct Box[T]
  value: T
end

module Shapes
  @Derive(key)
  struct Dot
    x: Float
  end
end

def shown(found: Result[User]) -> String
  return "error: #{found.message}" if !found.ok?

  "ok: #{found.unwrap!.key}"
end

def read[T](map: Map[String, String], seed: T) -> Result[Box[T]] = Box.from_map(map)

def key_of[T](box: Box[T]) -> String = box.key

def map_of[T](box: Box[T]) -> Map[String, String] = box |> to_map()

def show(map: Map[String, String]) -> String = map.keys.map { |name| "#{name}=#{map[name]}" }.join(";")

def main() -> Void
  ann = User(name: "ann", age: 41, nick: none)
  bo = User(name: "b|o", age: -7, nick: some("b"))
  puts("#{ann.to_map == Derive.to_map(ann)} #{show(ann.to_map)}")
  puts("#{bo.to_map == Derive.to_map(bo)} #{show(bo.to_map)}")
  puts("#{ann.key == Derive.key(ann)} #{ann.key}")
  puts("#{(bo |> key()) == Derive.key(bo)} #{bo.key}")
  maybe: Optional[User] = some(ann)
  puts("#{maybe&.key == some(Derive.key(ann))} #{maybe&.key}")
  puts("#{Box(value: 3).key == Derive.key(Box(value: 3))} #{Box(value: 3).key}")
  puts("#{Box(value: "x").to_map == Derive.to_map(Box(value: "x"))} #{show(Box(value: "x").to_map)}")
  puts("#{Shapes.Dot(x: -0.0).key == Shapes.Dot(x: 0.0).key} #{Shapes.Dot(x: 1.5).key}")
  puts("#{shown(User.from_map(bo.to_map)) == shown(Derive.from_map(bo.to_map))} #{shown(User.from_map(bo.to_map))}")
  puts("#{User.from_map(ann.to_map).unwrap! == ann} #{shown(User.from_map({"name": "x", "age": "2", "extra": "y"}))}")
  puts("#{!User.from_map({"name": "x"}).ok?} #{shown(User.from_map({"name": "x"}))}")
  puts("#{!User.from_map({"name": "x", "age": "old"}).ok?} #{shown(User.from_map({"name": "x", "age": "old"}))}")
  boxed: Result[Box[Int]] = Box.from_map({"value": "3"})
  puts("#{boxed.unwrap!.key == Box(value: 3).key} #{Box[Float].from_map({"value": "2.5"}).unwrap!.value}")
  named = User.from_map(map: {"name": "n", "age": "5"})
  puts("#{named.unwrap!.key == Derive.key(User(name: "n", age: 5, nick: none))} #{named.unwrap!.name}")
  generic = read({"value": "4"}, 0)
  puts("#{generic.unwrap!.value == 4} #{key_of(Box(value: true))} #{show(map_of(Box(value: 1.5)))}")
end
