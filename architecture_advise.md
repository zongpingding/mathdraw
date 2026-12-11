1. sweep 可以使用封闭/开放曲线进行扫描
2. "仅保留可选高级提示 withSolver 供调试", 这个选线开放给用户, 可以让用户自行覆盖默认的 solver(其实就是尽量保证后端的透明)
3. 目前的 realtime-tex 先不着急, 预留一个接口即可 -- 毕竟它只提供排布好的一串执行轮廓, 我们只需要实现文字的 wrapOnto 就可以保证之后接入 realtime-tex 甚至其他的 tex 排版引擎都可以
4. 能尽量少 overload 一些 Haskell 的特性吗 ? 尽量使用 Haskell 的核心功能 
