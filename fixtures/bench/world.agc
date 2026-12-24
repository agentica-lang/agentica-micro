# A simulation in steps: agents by index in a list, the cells they stand on in
# a map, and a few rules that read and replace small nested structs.
struct Vec2
  x: Float
  y: Float
end

struct Agent
  id: Int
  at: Vec2
  goal: Vec2
  speed: Float
  energy: Int
  visits: Int
end

struct World
  agents: List[Agent]
  cells: Map[Int, Int]
  tick: Int
  arrived: Int
end

def cell(at: Vec2) -> Int
  (at.x / 32.0).to_i! * 100 + (at.y / 32.0).to_i!
end

def goal_of(id: Int, visits: Int) -> Vec2
  Vec2(x: ((id * 53 + visits * 211) % 640).to_f, y: ((id * 97 + visits * 389) % 960).to_f)
end

def walk(agent: Agent) -> Agent
  dx = agent.goal.x - agent.at.x
  dy = agent.goal.y - agent.at.y
  far = Math.sqrt(dx * dx + dy * dy)
  if far <= agent.speed
    visits = agent.visits + 1
    return agent.with(at: agent.goal, goal: goal_of(agent.id, visits), visits: visits)
  end
  part = agent.speed / far
  agent.with(at: Vec2(x: agent.at.x + dx * part, y: agent.at.y + dy * part))
end

def fed(agent: Agent, crowd: Int) -> Agent
  if crowd > 2
    return agent.with(energy: agent.energy - crowd)
  end
  if agent.energy < 100
    return agent.with(energy: agent.energy + 1)
  end
  agent
end

def step(world: World) -> World
  agents = world.agents
  arrived = world.arrived
  cells: Map[Int, Int] = {}
  i = 0
  while i < agents.size
    agent = walk(agents[i])
    if agent.visits != agents[i].visits
      arrived += 1
    end
    agents = agents.set(i, agent)
    key = cell(agent.at)
    cells = cells.put(key, cells.get(key, 0) + 1)
    i += 1
  end
  agents = agents.map do |agent| fed(agent, cells.get(cell(agent.at), 0)) end
  World(agents: agents, cells: cells, tick: world.tick + 1, arrived: arrived)
end

def main() -> Void
  agents = (0...80).map do |id|
    Agent(
      id: id,
      at: goal_of(id, 0),
      goal: goal_of(id, 1),
      speed: (id % 4 * 20 + 9).to_f,
      energy: 90,
      visits: 1,
    )
  end
  world = World(agents: agents, cells: {}, tick: 0, arrived: 0)
  ticks = 20 * (System.args.size + 1)
  while world.tick < ticks
    world = step(world)
  end
  energy = world.agents.reduce(0) do |sum, agent| sum + agent.energy end
  puts("world #{ticks}: #{world.arrived} #{energy} #{world.cells.size}")
end
