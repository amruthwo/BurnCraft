# Layers and burning

## Layers

Each palette color is a layer with its own settings (Layers panel):

- **Mode**: Line (follow outlines), Fill (scan back and forth), Fill + Line, Offset Fill, Image.
- **Offset Fill** fills with rings that follow the shape's outline, from the edge inward, instead of straight lines. It suits round and thin shapes, and the head hardly has to stop and turn. Pictures and open lines aren't filled.
- **Speed** (mm/s), **Max / Min power** (%), **Passes**, **Line interval** for fills, scan angle, cross-hatch, bi-directional.
- **Fill shapes individually** finishes each shape before moving on — much faster when shapes are far apart.
- **Constant Power Mode** burns the layer at constant power (M3) instead of dynamic power (M4).
- **Overscan** (fills and images): the head runs on past each end of a scan line with the laser off, so it's at full speed while it burns and edges come out even. It's a percentage of the speed: 2.5% at 100 mm/s is 2.5 mm. It never runs off the bed.
- **Kerf offset** (cut layers): the laser cuts away a thin line of material, so parts come out slightly small and holes slightly big. The kerf offset moves cuts outward on outer edges and inward on holes. Measure the width of a test cut and use half of it. A negative value does the opposite (for inlays).
- **Tabs** (cut layers): short places the laser skips so parts stay in the sheet until you snap them out. Choose a number of tabs per shape or one every so many mm, and the tab width. **Skip holes** leaves shapes inside other shapes without tabs, so their scrap falls out.
- **Burn** and **Show** switch a layer's output and visibility. T1 and T2 are tool layers and never burn (T2 holds construction lines).

## Color defaults

Each color in the bottom palette can have its own **default** settings: mode, speed, power, passes and the rest, and a material if the layer is linked to one. A color starts with its default in every new project, and the first time it's used in any project. Change a layer in a project and only that project changes.

- **Default → Use for this color** (under the layer's settings) makes this layer's settings the color's default. Other colors keep theirs.
- **Default → Reset to default** puts the layer back to its color's default. Hover over either button to see the default.
- **Save Layer Defaults** (Laser tab) does the same for every color used in the project at once. Colors the project doesn't use keep their defaults.
- A color without a saved default starts with BurnCraft's own settings.

For example: apply your "Plywood 3 mm cut" material to the red layer and press **Use for this color**. From then on, red starts as that cut in every project.

## Test & Calibrate

**Test & Calibrate** (Laser tab) makes a labeled test design in a new tab, ready to burn:

- **Power × speed grid**: squares (filled, outlined or a gradient picture), each at its own power (across) and speed (down).
- **Cut-through ladder**: squares cut at different speeds and numbers of passes. The ones that drop out cut through.
- **Line interval (LPI)**: filled squares at different intervals. The lowest lines per inch that still looks solid is the fastest.
- **Focus ramp**: a line with a scale. Prop one end of the material up; the thinnest part of the line is in focus.
- **Kerf and fit**: a kerf gauge (ten strips in a frame) and a row of slots for your material's thickness. Push the strips to one side, measure the gap and type it in the window: it works out the kerf offset and can put it on a layer. The slot that fits snugly shows how much to allow for joints.
- **Picture modes strip**: the same gradient in every picture mode.
- **Color on metal**: squares at different frequencies and pulse widths, for MOPA fiber lasers on stainless steel or titanium.
- **Fine detail ladder**: text from 4 mm down to 0.5 mm, holes from 2 mm to 0.2 mm, and line pairs with gaps down to 0.05 mm.

Each square of a test burns with its **own settings** (shown in Properties when you select it), so a whole grid fits on one layer. The labels are on their own layer, burned lightly: check its settings before burning.

## Burn Colony tiles and the BurnAnt

The **Burn Colony** tiles are small collectibles that record the settings that worked, so they stack up into a reference collection for your laser:

- In **Materials**, choose a tile size (card 80 × 50 mm, large card 120 × 80 mm or a 60 mm coin) and press **Colony tile** on a material. The tile has the ant mark, its serial number (**Ant #1**, #2… counted on this computer), the material, the laser, the settings, the date, a keyring hole, a sample burned with the saved settings and a **QR code holding the settings themselves**: scan it with any phone to read how it was made (no website involved).
- In **Test & Calibrate**, tick **On a Colony tile** to put the test on the smallest standard card it fits, with the ant mark, its serial number and a QR code with the test's settings.
- The **BurnAnt benchmark** (Test & Calibrate) is one standard 80 × 50 mm card, like a Benchy for 3D printers: a gradient, a dithered ant, fine text from 2 to 0.5 mm, small holes, a washer that drops out when the inside and outside cuts go through, boxes to tick and lines to write the speed, power and date on. Burn one on each new material or laser and compare them.
- The tiles' cut, engrave and score layers start with ordinary settings, named "(check)": set them for your material first. The QR code's dots are 0.35–0.5 mm (smaller when a material has many settings), so focus the laser well.

## Materials

The **Materials** library keeps the settings that worked, for each material, thickness and laser.

- After a test, select the square you liked best and press **Save as material…** in Properties. Or save a whole layer's settings with **Save as material…** in the Layers panel.
- A layer's **Material** list applies a saved material to it. **Unlink** keeps the settings but forgets which material they came from.
- **Materials** (Laser tab) lists your library: rename, add notes, apply, delete, and **Export…** or **Import…** it as a file to share.
- The library is kept in BurnCraft's data folder (in the browser: the browser's storage for this site).

## Tabs by hand

**Tabs** (Laser tab, Cutting) puts tabs exactly where you want them: click on a cut outline to add one, click a tab (the small orange marks) to remove it. Tabs placed by hand replace the layer's automatic ones on that outline, and they're used even when the layer's Tabs box is off. The layer's **Tab width** sets their length. Preview shows the gaps.

## Preview

**Preview** draws the job as the laser will run it, with cut distance, travel and estimated time. **Play Preview** (a play button on a screen) animates it. Shapes outside the bed are outlined in red and left out of the job.

The Laser tab keeps the controls apart: **Preview** (Preview, Play Preview, Frame) never burns: Frame only moves the head around the outline with the laser off. **Burn** (Start, Pause, Stop) fires the laser. Start is the only orange button with the "fire" icon.

## Cut order

Layers burn in the order of the Layers list, top first: drag a layer by its dotted handle to move it. The order is saved with the project. Within a layer BurnCraft uses LightBurn-compatible defaults: nearest shape next, inner shapes before the shapes around them, and open lines from whichever end is closer. Change these in Settings > Cut optimization.

## Running a job

- **In the browser** (Chrome or Edge): press **Choose port…** in the Laser panel, pick the laser's USB serial adapter, then **Connect**. Only GRBL-type lasers work this way. **This is experimental:** stay with the laser and keep its emergency stop or power switch within reach. If the tab is closed, the browser crashes or the computer sleeps during a job, the laser stops getting commands and may stop with the beam on. For long jobs, use the desktop app.
- **G-code lasers**: choose the port and speed in the Laser panel and press **Connect**. **Frame** traces the job outline, **Start** burns, **Pause** and **Stop** control it. The Laser panel shows elapsed and remaining time.
- **When something goes wrong** (G-code lasers): if the laser reports an error or an alarm, BurnCraft stops the job, turns the beam off and says what the laser meant. It does the same when the laser restarts or the connection is lost, but then it can't reach the laser: check that the beam is off yourself.
- **Closing BurnCraft during a job** asks first, and then stops the laser. The computer doesn't go to sleep by itself while a job runs. Closing a laptop's lid can still stop it.
- **Continuing a job** (G-code lasers): after a job is stopped, press **Continue it…** in the Laser panel. The preview shows about where it stopped. Move the slider if that's not right, then press **Start from Here**. The job goes on from the beginning of the line or shape there. Don't move the material. If the laser has home switches, press **Home** first, because after a stop the head can be in another place than the laser thinks. Start from Here also works for any other job in the preview. A job that used **Set origin here** can't be continued, because the laser forgets that origin when it stops.
- **Start from** (Laser panel, G-code lasers) sets where the job goes:
  - **Absolute coordinates**: where it sits on the bed in BurnCraft (the default).
  - **User origin**: the job's anchor point goes to a point you save. Type it, or press **Here** to use the head's position (connect and home first).
  - **Current position**: the job's anchor point goes where the head is now. Frame brings the head back to that point afterwards, so Start still begins there.
  - **Job anchor** (the nine dots) picks which point of the job that is: a corner, an edge's middle or the center.
  - BurnCraft still checks that the job stays on the bed. A laser that hasn't been homed doesn't know where its head is on the bed, so with Current position BurnCraft can only check that the job is no bigger than the bed: Frame it first.
- **Save G-code** writes the job as a file named Project_-_Device_-_Time.gcode. With Current position, the file starts from wherever the head is when it runs.
- **Z** (Laser panel): **Up** and **Down** move the head by the step you pick, to set the focus. They show when **Settings → Z axis** is ticked. BurnCraft doesn't know how much room there is under the head, so use small steps near the work.
- **Macros** (Laser panel): your own buttons that send G-code. **Allow during a job** lets one run while a job is burning, but only with M commands that leave the head and the beam alone, such as M8 and M9 for air assist.
- **Marlin and Snapmaker 2.0** lasers: **Pause** and **Stop** aren't instant, because the controller first gets through commands it already has. Keep the machine's own emergency stop within reach. This hasn't been tested on real machines yet: start at low power on scrap.
- **Snapmaker 2.0**: choose your **Laser module** in Settings. The 40 W module can burn at full power, or at half power for a finer line. The 20 W, 40 W and 2 W modules get buttons for their **Crosshair** in the Laser panel. It can be a little beside the place where the laser burns.
- **Bambu Lab R1** (experimental, not yet tested on a real machine; flat jobs only):
  - Choose **Settings → Controller → Bambu Lab R1**, then press **Import Bambu's profile** in the Laser panel. It's the .lbvendor file from Bambu's wiki page "Starting an R1 Job via LightBurn Slicing", and holds the machine's own start and end commands.
  - Enter the focus height for each job: the material's thickness when it lies on the slats, or the distance measured by Bambu Suite, which is more exact. BurnCraft forgets it when it closes, so an old height isn't used by mistake.
  - Press **Save G-code**. In Bambu Suite choose **File → Import → Send Print File**, check the job, and press the button on the R1. Start at low power on scrap.
- **Untested lasers**: before the first job on a Ruida, Marlin, Snapmaker 2.0 or Bambu Lab R1 laser, BurnCraft says that it hasn't been tried on a real one yet. If you try it, please tell us how it went, good or bad: the notice has a link.
- **Ruida** controllers: enter the controller's IP address; **Start** sends the job over the network, **Frame** goes around it with the laser off, and **Home**, **Pause**, **Resume** and **Stop** work from the Laser panel. Save G-code writes an .rd file for a USB stick. **This hasn't been tested on a real Ruida laser yet:** frame first, start at low power on scrap, and stay next to the Stop button on the laser's own panel, because a Stop sent over the network may not get through.
- **Ruida over USB:** choose **USB cable** in the Laser panel, then the laser's port. The laser doesn't confirm what it gets over USB, so BurnCraft asks for its status: you see whether it runs, where the head is and when it has finished. Once a job is sent, the laser burns it by itself, also after BurnCraft is closed.
