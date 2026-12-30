# 翡 · 造型与声音

此目录下的 C++ 程序生成翠鸟、鱼、羽毛、蛋壳和水面。桌宠与独立短片复用同一条时间线。鱼游动和甩尾时，中心保持在水面以内。入水后水花和波纹独立消散。桌面版输出透明帧，短片另有跟拍镜头和拟音。

## 生成

原构建使用 Apple Silicon macOS、Clang C++17、Homebrew libpng、FFmpeg、Node.js 和 sharp，以及 Python 3、Pillow、NumPy 和 SciPy。以下命令从项目根目录执行。sharp 需要可被 Node 解析，可用 NODE_PATH 指向已有依赖目录。

```sh
python3 tools/fluff/generate.py
node tools/fluff/landscape.cjs
node tools/fluff/installer.cjs
bash tools/fluff/icons.sh
bash tools/fluff/audio.sh
bash tools/fluff/watercheck.sh
python3 tools/verify_materials.py
python3 tools/fluff/showroom.py
(cd tools/fluff && bash export.sh)
```

- 默认并发渲染 8 路，可用 KF_JOBS 调整。单独重绘翻车可执行 `python3 tools/fluff/generate.py miss`。若改共享的鱼模型，还应重绘衔鱼和吞鱼等动作。
- 22 组本体和 3 组访客共 448 张 320 × 320 透明帧。生成阶段同时输出清单，以及 Windows 逐帧和备用命中表。单独重建命中表可运行 `python3 tools/gen_sprites.py`。
- 增量重绘蹬腿、落脚、打盹和蹭手可执行 `python3 tools/fluff/generate.py push settle drowse nuzzle`。前三段分别占 `fly` 开头 4 帧、`idle` 开头 3 帧和 `sleep` 开头 3 帧，进入状态时只播放一次。调整帧数时一并更新 Swift 的 `SpriteLibrary.frameIndex`、Windows 的 `sprite.ts` 和 `shell/input.rs`。蹭手是 `happy` 末尾 6 帧，和鼠标打招呼时要到「熟悉」才会播完。
- 原创景物、托盘和 15 张辅助图由 landscape.cjs 生成。它调用 glass.cjs 绘制固定撞点的玻璃裂纹，调用 dropping.cjs 绘制收边和散点。installer.cjs 生成安装器横幅与侧图。icons.sh 生成 PNG、ICO 和 ICNS。
- cues.py 和 foley.py 合成 14 个 24 kHz PCM 音效，两端共用。翻车音效使用 6.6 秒独立时间线。导出的 MP4 使用同一音轨并编码为 48 kHz AAC。GIF 仅供静音检查。
- showroom.py 在执行目录生成自包含的动作图鉴。点击有声播放后可选动作、调速、翻转、切换背景、暂停或拖动帧位置。
- 独立短片输出 movie.mp4，1440 × 960，30 fps，共 198 帧。可执行 `./film 84 2 720 1.0 sample.png 2` 单看 2.8 秒处。依次指定帧号、每轴采样倍率、宽度、毛发系数、路径和时间采样数。

有声动作展示可在项目根目录运行 `node tools/fluff/motion.cjs 动作预览.mp4`，需要 sharp 和 FFmpeg。展示使用桌宠动画原帧，另配水岸展示背景、树枝和片名。
