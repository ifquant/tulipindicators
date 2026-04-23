# 0150 - 在 README 补 Rust crate Quick Start 说明不需要 C 链接

这笔提交把 README 的 Rust 使用入口再收紧一点：明确告诉 Rust 用户，这个库可以作为普通 Cargo library 使用，不需要额外编译或链接 C 代码。

## 背景

仓库里同时保留了原始 C 实现和 Rust 实现。对第一次打开项目的人来说，容易误以为使用 Rust 版本也需要处理 C 编译产物。实际上当前 Rust crate 的入口是根目录 `Cargo.toml`，`[lib]` 指向 `rust/src/lib.rs`，Rust 项目可以直接通过 Cargo 依赖使用。

## 变更

README 的 `Rust API` 部分新增了一个最小 Quick Start：

- `Cargo.toml` 的 path dependency 示例。
- `Rsi.run_single(...)` 的最小调用示例。
- 明确说明 Rust 用户不需要编译或链接 `c/` 下的源码。

## 经验点

当仓库同时包含多语言实现时，README 要先回答“我怎么把它接进我的项目”，再解释更复杂的 API 分层。否则即使 API 本身设计得很好，外部用户也会先卡在构建模型上。
