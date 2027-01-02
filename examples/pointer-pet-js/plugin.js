/**
 * @id pointer_pet
 * @name Pointer pet (example)
 * @version 0.1.0
 * @description A little ghost that follows the mouse over Discord
 * @author Cheterin Group
 * @layers ui
 * @events PHOECORD_TIMER, MESSAGE_CREATE, TYPING_START, PRESENCE_UPDATE
 * @rights overlay
 */

// The ghost, 16 by 16, a PNG drawn for this example.
const GHOST = new Uint8Array([
  137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 16, 0, 0, 0, 16, 8, 6,
  0, 0, 0, 31, 243, 255, 97, 0, 0, 0, 74, 73, 68, 65, 84, 120, 218, 99, 96, 160, 5, 208, 208,
  176, 249, 143, 140, 73, 214, 248, 250, 245, 87, 20, 76, 148, 65, 216, 52, 98, 51, 136, 54, 6,
  32, 107, 198, 229, 5, 188, 134, 80, 213, 0, 178, 188, 49, 106, 0, 238, 88, 64, 79, 153, 48,
  54, 134, 33, 232, 18, 200, 124, 108, 114, 56, 93, 129, 139, 79, 82, 134, 34, 21, 0, 0, 242,
  31, 180, 85, 56, 54, 128, 126, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130
]);

const TICK = 50; // the shortest timer there is
let at = null;
let running = false;

function step(host) {
  const mouse = host.pointer();
  if (at === null) {
    at = mouse ? { x: mouse.x, y: mouse.y } : { x: 40, y: 40 };
  }
  if (mouse) {
    // A fifth of the way each step, a little below and beside the pointer.
    at.x += (mouse.x + 14 - at.x) / 5;
    at.y += (mouse.y + 14 - at.y) / 5;
  }
  // Shown again every step: a sprite left alone for 10 seconds goes away by itself.
  host.spriteShow("ghost", "ghost", { x: at.x, y: at.y, scale: 2 });
}

export default {
  onEvent(event, host) {
    if (event.type === "dispatch" && event.name === "PHOECORD_TIMER") {
      if (event.payload.tag !== "step") return;
      try {
        step(host);
        host.schedule(TICK, "step");
      } catch (error) {
        // No window yet, or not Windows: the next event tries again.
        running = false;
      }
    } else if (!running) {
      try {
        host.spriteImage("ghost", GHOST);
        host.schedule(TICK, "step");
        running = true;
      } catch (error) {
        host.log(String(error));
      }
    }
  },
};
