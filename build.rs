//! Сборка для Windows XP (`MUS_TERM_XP=1`, цель `i686-pc-windows-msvc`): программа
//! линкуется с VC-LTL5 и YY-Thunks — они подставляют функции, которых в XP нет.
//! Обычные сборки этот шаг не затрагивает.
//!
//! Приложение в окне (feature "app") для Windows получает иконку в exe.

fn main() {
    println!("cargo:rerun-if-env-changed=MUS_TERM_XP");
    if std::env::var_os("MUS_TERM_XP").is_some() {
        thunk::thunk();
    }
    #[cfg(feature = "app")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/app/mus-term.rc");
        println!("cargo:rerun-if-changed=assets/app/icon.ico");
        let embedded = embed_resource::compile("assets/app/mus-term.rc", embed_resource::NONE)
            .manifest_optional();
        if embedded.is_err() {
            println!("cargo:warning=иконка приложения не встроена в exe");
        }
    }
}
