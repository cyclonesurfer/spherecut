# Is clip 8's 360 export deterministic on odin? (4624000)

Clip 8's 360 project (/tmp/m3stack-h7/clip8-360.spherecut), the first 150 frames:
- `det-vk-*`: `spherecut render --range 0..150f` on the default decoder, Vulkan Video.
- `det-sw-*`: the same with `--decoder software`.
- `det-ag-1`: agents' `render` through `spherecut mcp`, from 0 to 5.005 s.

Every file was encoded with libx264. The per-frame hashes are the decoded pictures (`ffmpeg -map 0:v -f framemd5`).

| file | md5 | decode | frames | wall | frames that differ from det-vk-1 | the first that do |
|---|---|---|---|---|---|---|
| det-vk-1 | `0dbb521cc7cabf2134dc81ff5ea4a52d` | vulkan | 150 | 0:12.83 | 0 of 150 | [] |
| det-vk-2 | `006e92f06b04eaa4f90c3c94e2973bda` | vulkan | 150 | 0:12.92 | 61 of 150 | [1, 2, 3, 5, 6, 7, 8, 9] |
| det-vk-3 | `0cb8c797f4dd8def4ff4592340eace92` | vulkan | 150 | 0:12.77 | 118 of 150 | [1, 2, 3, 4, 5, 6, 7, 8] |
| det-sw-1 | `fc405c1645ef1fe6f243f63a5f8ffdf4` | software | 150 | 0:19.23 | 88 of 150 | [1, 2, 3, 4, 5, 6, 7, 8] |
| det-sw-2 | `bec040339efe1876dbcc722d26e16295` | software | 150 | 0:19.02 | 87 of 150 | [1, 2, 3, 5, 6, 7, 8, 9] |
| det-sw-3 | `47730f6938d6f2f4ac6a69cd5a7b8849` | software | 150 | 0:19.02 | 83 of 150 | [1, 2, 3, 5, 6, 7, 8, 9] |
| det-ag-1 | `f473a768372d458f2cc988c5fb630fb9` | vulkan | 150 | 0:13.13 | 117 of 150 | [1, 2, 3, 5, 6, 7, 8, 9] |

**Pairs within each set:**

- det-vk-1 against det-vk-2: 61 frames differ, the first [1, 2, 3, 5, 6, 7, 8, 9]
- det-vk-1 against det-vk-3: 118 frames differ, the first [1, 2, 3, 4, 5, 6, 7, 8]
- det-vk-2 against det-vk-3: 113 frames differ, the first [1, 2, 3, 4, 5, 6, 7, 8]
- det-sw-1 against det-sw-2: 60 frames differ, the first [1, 2, 3, 4, 5, 6, 7, 8]
- det-sw-1 against det-sw-3: 83 frames differ, the first [1, 2, 3, 4, 5, 6, 7, 8]
- det-sw-2 against det-sw-3: 85 frames differ, the first [1, 5, 6, 7, 8, 9, 10, 11]

All seven agree on 32 frames: [0, 58, 62, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115].
