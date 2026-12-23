"""The bot's brain. This is the file to change if you want a smarter bot.

Every tick, decide() runs the rules below from top to bottom. Each rule looks at
the world and gives some orders. Rules near the top get first pick of the fleets
and credits, so the order of the RULES list is the bot's order of priorities.

A rule is a function that takes three things:
    world     what your civilization knows right now   (see world.py)
    settings  your choices from settings.toml          (see settings.py)
    orders    where you give orders                    (see orders.py)

To add your own rule, write a function like these and put its name in RULES.
"""
import logging

log = logging.getLogger("bot")

SETTLER_STRENGTH = 10       # warships in a fleet that only goes to claim planets
TRACK_IS_FULL = 15_000      # past this, more investment in a track adds almost nothing


def recover_homeworld(world, settings, orders):
    """If the homeworld is lost, take it back before time runs out. Nothing else matters."""
    home = world.homeworld
    if not world.in_strikeback or home is None:
        return
    ticks_left = world.strikeback_ends - world.tick
    here = orders.idle(world.my_warfleets_in(home.system))
    everything = world.my_power(sum(f.strength for f in world.my_warfleets()))
    needed = world.defence_of(home)

    # Too weak to win? Tell the whole galaxy where the conqueror is.
    if everything < needed and world.can_broadcast:
        orders.broadcast()

    if home.is_free:
        for fleet in here[:1]:
            orders.colonize(fleet, home)
    elif world.my_power(sum(f.strength for f in here)) > needed * 1.05 or ticks_left <= 1:
        for fleet in here:
            orders.attack(fleet, home)
    for fleet in here:
        orders.hold(fleet)      # wait there for the others

    for fleet in orders.idle(world.my_warfleets()):
        if world.travel_ticks(fleet.system, home.system) <= ticks_left:
            orders.move(fleet, home.system)

    # Put every credit into warships, as close to home as possible.
    if home.is_free:
        orders.reserve(world.rules.colonize_cost)
    base = world.closest(world.my_planets(), home.system)
    if base:
        orders.build_warships(base, orders.spendable // world.rules.warship_cost)


def attack_planets(world, settings, orders):
    """Attack planets in the systems where our fleets already are, if we should win."""
    for system_id in {f.system for f in orders.idle(world.my_warfleets())}:
        fleets = orders.idle(world.my_warfleets_in(system_id))
        power = world.my_power(sum(f.strength for f in fleets))
        targets = [p for p in world.enemy_planets() if p.system == system_id
                   and power >= world.defence_of(p) * safety_margin(settings)]
        if targets:
            best = max(targets, key=lambda p: planet_value(world, p))
            for fleet in fleets:
                orders.attack(fleet, best)


def defend_planets(world, settings, orders):
    """When a rival fleet that could beat us is next to our planets, bring help."""
    threats = []
    for system_id in world.my_systems():
        rivals = sum(f.strength for f in world.rival_fleets if f.system == system_id)
        if rivals > 0:
            planets = world.my_planets_in(system_id)
            threats.append((system_id == world.home_system, sum(p.yield_ for p in planets),
                            system_id, rivals))

    for is_home, _, system_id, rivals in sorted(threats, reverse=True):
        planets = world.my_planets_in(system_id)
        weakest = min(planets, key=world.garrison_strength)
        if is_home and world.homeworld.owner == world.me:
            weakest = world.homeworld
        # Defenders fight harder, so a smaller force can hold.
        fleets = world.my_warfleets_in(system_id)
        already_fixed = sum(f.strength for f in fleets if f.id in orders.busy)
        ours = world.my_power(world.garrison_strength(weakest)
                              + already_fixed) * world.rules.defender_bonus
        # Keep only the fleets we need here, smallest first, so a big army stays free.
        for fleet in sorted(orders.idle(fleets), key=lambda f: f.strength):
            if ours >= rivals * 1.2:
                break
            orders.hold(fleet)
            ours += world.my_power(fleet.strength) * world.rules.defender_bonus
        if ours >= rivals * 1.2:
            continue

        reach = 1 + round(6 * settings.defence)
        helpers = [f for f in orders.idle(world.my_warfleets())
                   if world.travel_ticks(f.system, system_id) <= (2 * reach if is_home else reach)]
        for fleet in sorted(helpers, key=lambda f: world.travel_ticks(f.system, system_id)):
            if ours >= rivals * 1.2:
                break
            if orders.move(fleet, system_id):
                ours += world.my_power(fleet.strength) * world.rules.defender_bonus

        if ours < rivals * 1.2:
            gap = (rivals * 1.2 - ours) / world.my_power(world.rules.defender_bonus)
            share = 1.0 if is_home else settings.defence
            affordable = orders.spendable * share // world.rules.warship_cost
            orders.build_warships(weakest, min(gap + 1, affordable))


def stay_stable(world, settings, orders):
    """Invest in population before the empire is too big to hold together."""
    needed = world.rules.population_investment_for(world.planets_owned + 2)
    shortfall = needed - world.invested["population"]
    if shortfall > 0:
        share = 1.0 if world.stability < 500 else 0.5
        orders.invest("population", min(shortfall, orders.spendable * share))


def survey_home(world, settings, orders):
    """Scout every planet around the home star. Missions are locked until this is done."""
    unknown = [p for p in world.planets_in(world.home_system) if not p.surveyed]
    if not unknown or world.in_strikeback:
        return
    scouts = orders.idle(world.my_scouts())
    for scout in scouts:
        if scout.system != world.home_system:
            orders.move(scout, world.home_system)
        elif unknown:
            orders.survey(scout, unknown.pop(0))
    if not world.my_scouts() and world.my_planets():
        base = world.closest(world.my_planets(), world.home_system)
        orders.build_scout(base)


def guard_home(world, settings, orders):
    """Keep part of the fleet at home, once there is something outside to leave for."""
    if not world.owns_planets_outside_home or world.homeworld.owner != world.me:
        return
    target = guard_target(world, settings)
    at_home = orders.idle(world.my_warfleets_in(world.home_system))
    big_enough = [f for f in at_home if f.strength >= target]
    if target <= 0 or not at_home:
        return
    if big_enough:
        orders.hold(min(big_enough, key=lambda f: f.strength))
        return
    for fleet in sorted(at_home, key=lambda f: -f.strength):
        orders.hold(fleet)
        target -= fleet.strength
        if target <= 0:
            return


def colonize_planets(world, settings, orders):
    """Claim free planets in the systems where our fleets already are."""
    if not ready_to_grow(world, settings):
        return
    room = world.planets_supported + 3 - world.planets_owned
    for planet in sorted(world.free_planets(), key=lambda p: -p.yield_):
        fleets = orders.idle(world.my_warfleets_in(planet.system))
        rivals = sum(f.strength for f in world.rival_fleets if f.system == planet.system)
        if room <= 0 or not fleets:
            continue
        if rivals > 0 and world.my_power(sum(f.strength for f in fleets)) < rivals * 1.2:
            continue            # we would lose a fight over it
        # A fight needs the strongest fleet. Otherwise the smallest one can do it.
        pick = max if rivals > 0 else min
        fleet = pick(fleets, key=lambda f: f.strength)
        if orders.spendable >= world.rules.colonize_cost:
            orders.colonize(fleet, planet)
        else:
            orders.reserve(world.rules.colonize_cost)
            orders.hold(fleet)  # wait here until we can pay
        room -= 1


def explore(world, settings, orders):
    """Send scouts on missions to new stars, once the odds are good enough."""
    if world.in_strikeback or any(not p.surveyed for p in world.planets_in(world.home_system)):
        return
    # risk 0 waits for 95% odds, and risk 1 goes at 50%.
    acceptable = 0.95 - 0.45 * settings.risk
    if not world.free_planets():
        acceptable -= 0.2       # nowhere left to grow, so take a bigger chance
    acceptable = max(0.5, acceptable) - 0.001

    already_going = {f.going_to for f in world.fleets if f.going_to}
    frontier = [(system.id, lane) for system in world.systems.values() if system.charted
                for lane in system.lanes
                if not world.is_charted(lane.to) and lane.to not in already_going
                and (lane.mission_success or 0) >= acceptable]
    if not frontier:
        return

    for scout in orders.idle(world.my_scouts()):
        if not frontier:
            return
        start, lane = min(frontier, key=lambda item: (
            world.travel_ticks(scout.system, item[0]) + item[1].ticks, -item[1].mission_success))
        if world.travel_ticks(scout.system, start) == float("inf"):
            continue
        frontier = [item for item in frontier if item[1].to != lane.to]
        if scout.system != start:
            orders.move(scout, start)
        elif orders.spendable >= world.rules.mission_cost:
            orders.launch_mission(scout, lane.to)
        else:
            orders.reserve(world.rules.mission_cost)
            orders.hold(scout)

    scouts_wanted = 1 + round(2 * settings.expansion)
    if frontier and len(world.my_scouts()) < scouts_wanted and world.my_planets():
        if orders.spendable >= world.rules.scout_cost:
            orders.build_scout(world.closest(world.my_planets(), frontier[0][0]))


def send_fleets(world, settings, orders):
    """Send idle fleets to the best place we know: a planet to claim or one to conquer."""
    if world.in_strikeback:
        return
    growing = ready_to_grow(world, settings)
    free = {}                   # system -> total yield of its free planets
    for planet in world.free_planets():
        free[planet.system] = free.get(planet.system, 0) + planet.yield_
    for fleet in world.my_warfleets():      # someone is already there or on the way
        free.pop(fleet.going_to or fleet.system, None)
    enemies = world.enemy_planets()

    for fleet in sorted(orders.idle(world.my_warfleets()), key=lambda f: -f.strength):
        power = world.my_power(fleet.strength)
        choices = []
        for system_id, value in free.items() if growing else ():
            choices.append((value, system_id))
        for planet in enemies:
            if power >= world.defence_of(planet) * safety_margin(settings):
                choices.append((planet_value(world, planet) * 2 * settings.aggression, planet.system))
        # Prefer valuable places, and divide by the travel time so close ones win.
        scored = [(value / (3 + world.travel_ticks(fleet.system, system_id)), system_id)
                  for value, system_id in choices if system_id != fleet.system]
        score, best = max(scored, default=(0, None))
        if score > 0:
            orders.move(fleet, best)
            free.pop(best, None)
        elif fleet.system not in world.my_systems() and world.my_planets():
            # Nothing to do. Go back to one of our planets, where new ships can join.
            orders.move(fleet, world.closest(world.my_planets(), fleet.system).system)

    # Still unclaimed systems? Build small fleets to go and claim them.
    settlers = sum(1 for f in world.my_warfleets() if f.strength <= 3 * SETTLER_STRENGTH)
    settlers_wanted = 1 + round(5 * settings.expansion)
    cost = SETTLER_STRENGTH * world.rules.warship_cost
    # New ships join any fleet that is waiting, so build where there isn't one.
    staying = {f.system for f in orders.idle(world.my_warfleets())} | {
        f.system for f in world.my_warfleets() if f.system and f.id in orders.busy
        and not any(a.get("fleet") == f.id and a["type"] == "move" for a in orders.actions)}
    for system_id in sorted(free, key=lambda s: -free[s]) if growing else ():
        yards = [p for p in world.my_planets()
                 if p.system not in staying and p.system not in orders.built_in]
        yard = world.closest(yards, system_id)
        if settlers >= settlers_wanted or not yard or orders.spendable < cost:
            break
        orders.build_warships(yard, SETTLER_STRENGTH)
        settlers += 1


def spend_the_rest(world, settings, orders):
    """Split what is left between warships and long-term investment."""
    if not world.my_planets():
        return
    budget = orders.spendable
    warship_share = min(0.75, 0.05 + 0.5 * settings.aggression + 0.4 * settings.defence)
    ours = sum(f.strength for f in world.my_warfleets())
    if not world.has_met_rivals:
        warship_share *= 0.3    # nobody to fight yet, so growing matters more
    elif ours < max((f.strength for f in world.rival_fleets), default=0):
        warship_share = max(warship_share, 0.6)     # we have seen a fleet bigger than all of ours
    track = next_investment(world, settings, budget)
    if track is None:
        warship_share = 1.0

    if track:
        orders.invest(track, budget * (1 - warship_share))
    planet = shipyard(world, settings)
    orders.build_warships(planet, budget * warship_share // world.rules.warship_cost)


# The bot's priorities, most important first.
RULES = [
    recover_homeworld,
    attack_planets,
    defend_planets,
    stay_stable,
    survey_home,
    guard_home,
    colonize_planets,
    explore,
    send_fleets,
    spend_the_rest,
]


# --- Small helpers the rules share ---

def safety_margin(settings):
    """How many times stronger than the defenders we want to be before attacking."""
    return 2.5 - 1.4 * settings.aggression


def planet_value(world, planet):
    """How much we want a planet. Taking a homeworld can knock out a whole civilization."""
    return planet.yield_ * (3 if planet.is_homeworld else 1)


def ready_to_grow(world, settings):
    """With low expansion, wait for current planets to fill up before claiming more."""
    mine = world.my_planets()
    limit = sum(p.population_limit for p in mine)
    fullness = sum(p.population for p in mine) / limit if limit else 1
    return fullness >= 0.9 * (1 - settings.expansion)


def guard_target(world, settings):
    """The fleet strength we want waiting at home."""
    return settings.defence * sum(f.strength for f in world.my_warfleets())


def next_investment(world, settings, amount):
    """The track that is furthest behind its share in settings.toml, or None if all are full."""
    tracks = [t for t, share in settings.investment.items()
              if share > 0 and world.invested[t] < TRACK_IS_FULL]
    total = sum(world.invested.values()) + amount
    return max(tracks, default=None,
               key=lambda t: settings.investment[t] * total - world.invested[t])


def shipyard(world, settings):
    """Where to build warships: at home if the guard is too small, otherwise with the main fleet."""
    planets = world.my_planets()
    at_home = sum(f.strength for f in world.my_warfleets_in(world.home_system))
    if world.homeworld.owner == world.me and (not world.owns_planets_outside_home
                                              or at_home < guard_target(world, settings)):
        return world.homeworld
    waiting = [f for f in world.my_warfleets()
               if f.system in world.my_systems() and f.system != world.home_system]
    if waiting:
        biggest = max(waiting, key=lambda f: f.strength)
        return world.closest(planets, biggest.system)
    outside = [p for p in planets if p.system != world.home_system]
    return max(outside or planets, key=lambda p: p.population)


def decide(world, settings):
    """Run every rule and return this tick's orders. A rule that crashes is skipped."""
    from .orders import Orders
    orders = Orders(world)
    for rule in RULES:
        try:
            rule(world, settings, orders)
        except Exception:
            log.exception("The rule %s crashed, so it was skipped this tick.", rule.__name__)
    return orders.actions
