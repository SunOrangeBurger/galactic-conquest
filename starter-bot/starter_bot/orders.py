"""Collects this tick's orders and keeps track of what is already spoken for.

Every method that gives an order returns True if the order was added, or False
if it can't work, for example because there aren't enough credits left. So you
never need to count credits or remember which fleets are busy.
"""
MAX_ORDERS = 200


class Orders:
    def __init__(self, world):
        self.world = world
        self.credits = int(world.credits)   # what is left to spend this tick
        self.reserved = 0                   # credits being saved for something
        self.actions = []                   # what will be sent to the server
        self.busy = set()                   # ids of fleets that already have a job
        self.claimed = set()                # planets being colonized this tick
        self.built_in = set()               # systems where ships were ordered

    # --- What can I still use? ---

    @property
    def spendable(self):
        """Credits left after setting aside what is being saved."""
        return max(0, self.credits - self.reserved)

    def reserve(self, amount):
        """Save credits for later, so that rules further down don't spend them."""
        self.reserved += int(amount)

    def hold(self, fleet):
        """Keep a fleet where it is this tick."""
        self.busy.add(fleet.id)

    def idle(self, fleets):
        """The fleets from this list that have nothing to do. Fleets on a journey don't count."""
        return [f for f in fleets if f.system and not f.going_to and f.id not in self.busy]

    # --- Fleet orders. Each fleet can have one per tick. ---

    def move(self, fleet, system_id):
        if fleet.system == system_id:
            return False
        return self._fleet_order(fleet, 0, type="move", system=system_id)

    def launch_mission(self, fleet, system_id):
        return self._fleet_order(fleet, self.world.rules.mission_cost,
                                 type="launch_mission", system=system_id)

    def survey(self, scout, planet):
        return self._fleet_order(scout, 0, type="survey", planet=planet.id)

    def attack(self, fleet, planet):
        return self._fleet_order(fleet, 0, type="attack", planet=planet.id)

    def colonize(self, fleet, planet):
        if planet.id in self.claimed:
            return False
        if self._fleet_order(fleet, self.world.rules.colonize_cost,
                             type="colonize", planet=planet.id):
            self.claimed.add(planet.id)
            return True
        return False

    # --- Everything else ---

    def invest(self, track, amount):
        amount = int(amount)
        return amount > 0 and self._add(amount, type="invest", track=track, amount=amount)

    def build_warships(self, planet, strength):
        strength = int(strength)
        cost = strength * self.world.rules.warship_cost
        if strength > 0 and self._add(cost, type="build", planet=planet.id,
                                      unit="warship", quantity=strength):
            self.built_in.add(planet.system)
            return True
        return False

    def build_scout(self, planet):
        return self._add(self.world.rules.scout_cost, type="build", planet=planet.id,
                         unit="scout", quantity=1)

    def broadcast(self):
        return self._add(0, type="broadcast")

    # --- Shared checks ---

    def _fleet_order(self, fleet, cost, **action):
        if fleet.id in self.busy or not fleet.system:
            return False
        if self._add(cost, fleet=fleet.id, **action):
            self.busy.add(fleet.id)
            return True
        return False

    def _add(self, cost, **action):
        if cost > self.credits or len(self.actions) >= MAX_ORDERS:
            return False
        self.credits -= cost
        self.actions.append(action)
        return True
