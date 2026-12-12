# Round 2: what changes the 360 export from run to run (4624000)

These are 150-frame exports (`--range 0..150f`), run one at a time. All were decoded on Vulkan Video and encoded with libx264. No kernel line appeared.

| set | runs | md5 | frames that differ between runs | the first that do |
|---|---|---|---|---|
| 360, `RADV_DEBUG=nodcc` | 3 | all three differ | 1 against 2: 89; 1 against 3: 67; 2 against 3: 109 | 1, 2, 3, 4…; 5, 6, 7… for 2 against 3 |
| flat yaw 90 | 3 | `a0203dbda7b854d09db1c6e75b025805` ×3 | 0 | none |
| 360, `--adapter cpu` (lavapipe) | 2 | both differ | 56 | 59, 60, 61, 63, 64, 65, 66, 67 |

**Times:** about 13 s a run with nodcc, 14 s for flat, and 54 to 55 s on lavapipe (1251% CPU).

**Adapter:** the `--adapter cpu` runs' JSON doesn't name the adapter they rendered on. Their decode path reads "vulkan".
