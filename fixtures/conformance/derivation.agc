# A derivation of the file: @Derivation(yaml) above two functions gives a struct with @Derive(yaml) both methods,
# next to the derivations of std/derive.
# @Derivation(row) gives derivations of the type, called on the struct's name, which binds their type parameter.
# Both read constants that are not literals, which only the derived calls reach, as does the derivation of
# lib/derivations.agc.
# @Derive(Tags.labeled) and @Derive(Cells.csv) name the derivations of an imported file and of a package module.

import Cells from "pkg/rows/csv/cells"
import Tags from "lib/derivations"

LINE_BREAK = ["\n"].first
FIELD_SEPARATOR = [","].first

@Derive(yaml, key)
struct User
  name: String
  age: Int
  nick: Optional[String]
end

@Derive(yaml, row, Cells.csv)
struct Box[T]
  value: T
end

@Derive(row)
struct Point
  x: Int
  y: Int
end

@Derive(Tags.labeled, Cells.csv)
struct Pen
  color: String
  size: Int
end

## The fields as YAML lines; a `none` field is `~`.
@Derivation(yaml)
def to_yaml[T](value: T) -> String
  lines: List[String] = []
  comptime for field in T.members
    comptime if field.type.optional?
      lines = lines.push("#{field.name}: #{value[field].map { |found| found.to_s }.unwrap_or("~")}")
    else
      lines = lines.push("#{field.name}: #{value[field]}")
    end
  end

  lines.join(LINE_BREAK)
end

## The number of fields.
@Derivation(yaml)
def yaml_size[T](value: T) -> Int
  count = 0
  comptime for field in T.members
    count += 1
  end

  count
end

## The field names, comma separated.
@Derivation(row)
def row_schema[T]() -> String
  names: List[String] = []
  comptime for field in T.members
    names = names.push(field.name)
  end

  names.join(FIELD_SEPARATOR)
end

## A value from the cells of a row, by field name; every field is an Int.
@Derivation(row)
def from_row[T](row: Map[String, Int]) -> Result[T]
  T.build do |field|
    comptime if field.type == Int
      case row.get(field.name)
        some(cell) -> ok(cell)
        none -> error("no cell #{field.name}")
      end
    else
      error("#{field.name} is not an Int")
    end
  end
end

def shown[T](box: Box[T]) -> String = box.to_yaml

def schema_of[T](box: Box[T]) -> String = Box[T].row_schema

def pair_csv[T](pair: Tags.Pair[T]) -> String = Tags.Pair[T].csv_header + " " + pair.to_csv

def main() -> Void
  ann = User(name: "ann", age: 41, nick: none)
  puts(ann.to_yaml)
  puts(ann.to_yaml == User(name: "ann", age: 41, nick: none).to_yaml)
  puts(ann.yaml_size)
  puts(ann.key)
  bo = User(name: "bo", age: 7, nick: some("b"))
  maybe: Optional[User] = some(bo)
  puts(maybe&.to_yaml.unwrap_or(""))
  puts(bo |> yaml_size())
  puts(Box(value: 3).to_yaml)
  puts(shown(Box(value: "s")))
  puts(Point.row_schema)
  puts(Point.row_schema() == Point.row_schema)
  point = Point.from_row({"x": 1, "y": 2}).unwrap!
  puts(point.x + point.y)
  puts(Point.from_row({"x": 1}).ok?)
  puts(Box[Int].from_row({"value": 5}).unwrap!.value)
  boxed: Result[Box[Int]] = Box.from_row({"value": 6})
  puts(boxed.unwrap!.value)
  puts(schema_of(Box(value: "s")))
  puts(Tags.Tag(name: "t").tagged)
  pen = Pen(color: "red", size: 2)
  puts(pen.label)
  puts(Pen.label_size)
  puts(Pen.csv_header)
  puts(pen.to_csv)
  puts(Box(value: 7).to_csv == Cells.to_csv(Box(value: 7)))
  puts(Box[Int].csv_header)
  puts(pair_csv(Tags.Pair(left: 1, right: 2)))
end
