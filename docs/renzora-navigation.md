# Zombie paths in Renzora

Open a Zombies Map scene in the 3D editor and wait for the level to load. Use **Edit zombie paths** in the viewport toolbar, or select the map in the hierarchy and open **Zombie Paths** in the Inspector. Stop Play or Simulate before editing.

The editor shows nearby nodes through the scenery. Fly closer to browse another room. The status bar shows the selected ID, gameplay zone, outgoing link count and next action.

| Marker | Meaning |
| --- | --- |
| Green circle | Original walking node |
| Cyan circle or arrow | Custom waypoint or connection |
| Amber diamond | Protected node. Select it to see why it is locked |
| Amber arrow | Traversal, blocked route or zone boundary |
| White outline | Node under the pointer |
| Yellow outline | Current selection |
| Red footprint | The zombie cannot stand here. Link checks run when you release |

## Change a route

1. Click a green node. Its arrows point toward its destinations. Drag Renzora's translation handles to move the node. Release to snap the feet to walkable ground and check every affected connection.
2. Choose **Extend both ways** and click a nearby floor. A cyan waypoint connects in both directions. Click again to extend from that waypoint. Press **Esc** to return to selection.
3. Choose **Add a one-way walk** and click a destination. To add the reverse direction, select the other end and repeat. A shortcut only works inside a walking area that the source graph already connects in that direction.
4. To replace an existing link, build the detour first. Select the original source, choose **Cut an outgoing walk** and click its old destination. The reverse direction is independent.
5. Use **Frame the selected zombie node** to bring it back into view. Press **Esc** in selection mode or switch tools to exit.

For example, the Origins starting room has walking nodes `node.native.2206` and `node.native.2210`. Extend from 2206, add a one-way connection from your waypoint to 2210, then cut the original 2206 → 2210 link. Zombies can still use 2210 → 2206 directly. The game chooses the least-cost route, so another valid detour may win if it is shorter.

## Save, test and recover

Use normal **Undo** and **Redo**. Each successful drag or connection edit is one history step. **Restore original position** returns a moved native node to its exported location. **Remove custom waypoint** also removes its incident links, provided the remaining graph still works.

Save the scene and use **Play Current Scene**. The map's `origins::ZombiePaths` component records only changed positions, new waypoints and added or removed directed links. Each scene can have a different route layout. Untouched scenes keep the original graph. Changing routes never rewrites the game export.

If a map change invalidates saved paths, Play rejects the changes together, keeps the original routes and logs the reason. Repair the blocking geometry or select the map and use **Zombie Paths → Restore original paths** to start again. Undo restores the previous edits.

## What the checks cover

- A failed operation leaves the scene and undo history unchanged. Read the notification or **Zombie paths** in the console.
- Use walkable floors in the source node's gameplay zone. Keep waypoints at least 25 cm apart on the same floor. Divide walks longer than 10 metres into shorter segments.
- The checks use the zombie's standing dimensions, step height, slope limit, exported solid and monster collision, closed doors and resolved static map colliders. Moving platforms, dynamic bodies and sensors do not count as permanent support. Give custom geometry a solid 3D collider before routing over it.
- Native traversal animations, spawn entrances, barricades, gated endpoints and unassigned nodes keep their original anchors. Reroute ordinary walking links around them. Custom nodes must retain a way into and back out of the original graph.
- The game keeps its live progression, obstruction and crowd behavior. Test both directions and door states in Play, especially near stairs and narrow passages.
