//! Сборка для Windows XP (`MUS_TERM_XP=1`, цель `i686-pc-windows-msvc`): программа
//! линкуется с VC-LTL5 и YY-Thunks — они подставляют функции, которых в XP нет.
//! Обычные сборки этот шаг не затрагивает.

fn main() {
    println!("cargo:rerun-if-env-changed=MUS_TERM_XP");
    if std::env::var_os("MUS_TERM_XP").is_some() {
        thunk::thunk();
    }
}
