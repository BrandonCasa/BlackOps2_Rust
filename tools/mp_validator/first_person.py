"""Check rendered players and weapons against a fixed camera, then fire a live burst."""

import math

from modes import Match


def changed_fraction(before, after, box):
    from PIL import Image, ImageChops

    with Image.open(before) as left, Image.open(after) as right:
        assert left.size == right.size
        bounds = tuple(round(value * size) for value, size in zip(box, left.size * 2))
        first = left.crop(bounds).convert("RGB")
        second = right.crop(bounds).convert("RGB")
        delta = ImageChops.difference(first, second).convert("L")
        return sum(delta.histogram()[20:]) / (delta.width * delta.height)


def validate(game):
    match = Match(game, "tdm")
    assert match.state["map"] == "mp_nuketown_2020"
    assert match.player(match.a)["local"]
    pitch = -math.atan2(.38, 10.5)
    images = {}

    def capture(name, weapon, enemy=False):
        # Manual fixed steps advance combat, but the gun animation and HUD run
        # on rendered frames. Let both sample the current pose before pausing.
        resumed = game.pause(False)
        game.wait(lambda state: state["tick"] >= resumed["tick"] + 48, timeout=60)
        match.state = game.pause(True)
        start = match.state["frame"]

        def ready(state):
            if state["frame"] < start + 45:
                return False
            actors = {actor["id"]: actor for actor in state["arsenal"]["actors"]}
            hands = actors.get(match.a)
            if not hands or hands["weapon"] != weapon or not hands["visible"]:
                return False
            if hands["ready"] != hands["players"]:
                return False
            return not enemy or actors.get(match.b, {}).get("visible", 0) > 0

        state = game.wait(ready, timeout=120)
        game.save(name, state)
        images[name] = str(game.screenshot(name))

    def switch():
        game.control(match.a, pitch=pitch, cycle=True)
        match.step(.10)
        game.control(match.a, pitch=pitch)
        match.step(1.5)

    # Turn off bot controls and let the map settle. Both comparisons keep the
    # camera still and exclude the radar, score, ammunition and streak panels.
    match.place(match.a, [8., -.60, 5.5], pitch=pitch)
    match.step(1.5)
    primary = match.player(match.a)["weapon"]
    capture("primary", primary)
    switch()
    secondary = match.player(match.a)["weapon"]
    assert primary != secondary
    capture("secondary", secondary)
    weapon_pixels = changed_fraction(images["primary"], images["secondary"], (.56, .59, .74, .78))
    assert weapon_pixels > .06, f"Weapon change did not reach the framebuffer ({weapon_pixels:.3%})"
    switch()
    capture("empty-street", primary)
    match.place(match.b, [8., -.60, -5.], yaw=math.pi)
    match.step(.7)
    capture("opponent", primary, True)
    enemy_pixels = changed_fraction(images["empty-street"], images["opponent"], (.48, .48, .52, .63))
    assert enemy_pixels > .04, f"Opponent did not reach the framebuffer ({enemy_pixels:.3%})"

    game.control(match.a, pitch=pitch, ads=True)
    match.step(.6)
    assert match.player(match.a)["ads"] > .95
    capture("aim", primary, True)
    before = match.player(match.a)["magazine"]
    game.control(match.a, pitch=pitch, ads=True, fire=True)
    match.step(.12)
    game.control(match.a, pitch=pitch, ads=True)
    assert match.player(match.a)["magazine"] < before
    assert match.player(match.b)["health"] < 100
    capture("fire", primary)
    match.step(.5)
    game.control(match.a, pitch=pitch, reload=True)
    match.step(.1)
    game.control(match.a, pitch=pitch)
    match.step(4.)
    assert match.player(match.a)["magazine"] == before
    capture("reloaded", primary)
    return {"images": images, "weapon_pixels": weapon_pixels, "enemy_pixels": enemy_pixels}
