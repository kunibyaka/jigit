//! Lightweight runtime localization. UI string literals are passed through
//! [`tr`]; when a Russian translation exists it is returned, otherwise the
//! original English text is used unchanged.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    Russian,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Russian];

    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Русский",
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::English => 0,
            Self::Russian => 1,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    CURRENT.store(language.code(), Ordering::Relaxed);
}

pub fn language() -> Language {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Language::Russian,
        _ => Language::English,
    }
}

/// Translate a UI string literal into the active language. Unknown strings
/// fall back to the original English text.
pub fn tr(text: &str) -> &str {
    if CURRENT.load(Ordering::Relaxed) == 1
        && let Some(translated) = russian(text)
    {
        return translated;
    }
    text
}

/// Format macro whose template can be localized. Generated arms translate
/// known templates; everything else falls back to `format!`.
#[macro_export]
macro_rules! tr_fmt {
    ("Results for \"{}\"" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Результаты по запросу \"{}\"" $(, $args)*)
        } else {
            format!("Results for \"{}\"" $(, $args)*)
        }
    };
    ("Showing issues and pull requests in {}. Add keywords to search inside." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показаны issues и pull requests из {}. Добавьте слова, чтобы искать внутри." $(, $args)*)
        } else {
            format!("Showing issues and pull requests in {}. Add keywords to search inside." $(, $args)*)
        }
    };
    ("Could not load checks: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить проверки: {}" $(, $args)*)
        } else {
            format!("Could not load checks: {}" $(, $args)*)
        }
    };
    ("{} tag(s)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Тегов: {}" $(, $args)*)
        } else {
            format!("{} tag(s)" $(, $args)*)
        }
    };
    ("Could not load tags: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить теги: {}" $(, $args)*)
        } else {
            format!("Could not load tags: {}" $(, $args)*)
        }
    };
    ("Keep current (@{})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Оставить текущего (@{})" $(, $args)*)
        } else {
            format!("Keep current (@{})" $(, $args)*)
        }
    };
    ("{} (personal)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} (личный)" $(, $args)*)
        } else {
            format!("{} (personal)" $(, $args)*)
        }
    };
    ("Could not load owners: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить владельцев: {}" $(, $args)*)
        } else {
            format!("Could not load owners: {}" $(, $args)*)
        }
    };
    ("{} · {} in progress" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · выполняется {}" $(, $args)*)
        } else {
            format!("{} · {} in progress" $(, $args)*)
        }
    };
    ("{} in progress" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("выполняется {}" $(, $args)*)
        } else {
            format!("{} in progress" $(, $args)*)
        }
    };
    ("Could not open file: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось открыть файл: {}" $(, $args)*)
        } else {
            format!("Could not open file: {}" $(, $args)*)
        }
    };
    ("Update {} is available (current {})." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Доступно обновление {} (текущая версия {})." $(, $args)*)
        } else {
            format!("Update {} is available (current {})." $(, $args)*)
        }
    };
    ("Current version: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Текущая версия: {}" $(, $args)*)
        } else {
            format!("Current version: {}" $(, $args)*)
        }
    };
    ("Version {} is available (current {})." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Доступна версия {} (текущая {})." $(, $args)*)
        } else {
            format!("Version {} is available (current {})." $(, $args)*)
        }
    };
    ("Asset: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Файл: {}" $(, $args)*)
        } else {
            format!("Asset: {}" $(, $args)*)
        }
    };
    ("Could not open page: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось открыть страницу: {}" $(, $args)*)
        } else {
            format!("Could not open page: {}" $(, $args)*)
        }
    };
    ("Jigit is up to date (v{})." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("У Jigit последняя версия (v{})." $(, $args)*)
        } else {
            format!("Jigit is up to date (v{})." $(, $args)*)
        }
    };
    ("Update check failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Проверка обновлений не удалась: {}" $(, $args)*)
        } else {
            format!("Update check failed: {}" $(, $args)*)
        }
    };
    ("Update {} installed; restart Jigit." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Обновление {} установлено; перезапустите Jigit." $(, $args)*)
        } else {
            format!("Update {} installed; restart Jigit." $(, $args)*)
        }
    };
    ("Update {} installed. Restart Jigit to use it." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Обновление {} установлено. Перезапустите Jigit, чтобы использовать его." $(, $args)*)
        } else {
            format!("Update {} installed. Restart Jigit to use it." $(, $args)*)
        }
    };
    ("Update installation failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Установка обновления не удалась: {}" $(, $args)*)
        } else {
            format!("Update installation failed: {}" $(, $args)*)
        }
    };
    ("Could not restart Jigit: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось перезапустить Jigit: {}" $(, $args)*)
        } else {
            format!("Could not restart Jigit: {}" $(, $args)*)
        }
    };
    ("current: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("текущий: {}" $(, $args)*)
        } else {
            format!("current: {}" $(, $args)*)
        }
    };
    ("Personal (@{})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Личный (@{})" $(, $args)*)
        } else {
            format!("Personal (@{})" $(, $args)*)
        }
    };
    ("Copied {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Скопировано {}" $(, $args)*)
        } else {
            format!("Copied {}" $(, $args)*)
        }
    };
    ("Local commit {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Локальный коммит {}" $(, $args)*)
        } else {
            format!("Local commit {}" $(, $args)*)
        }
    };
    ("Token check failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Проверка токена не удалась: {}" $(, $args)*)
        } else {
            format!("Token check failed: {}" $(, $args)*)
        }
    };
    ("Token is valid for @{}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Токен действителен для @{}" $(, $args)*)
        } else {
            format!("Token is valid for @{}" $(, $args)*)
        }
    };
    ("commented {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("прокомментировал {}" $(, $args)*)
        } else {
            format!("commented {}" $(, $args)*)
        }
    };
    ("opened {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("открыт {}" $(, $args)*)
        } else {
            format!("opened {}" $(, $args)*)
        }
    };
    ("· {} comments" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("· комментариев: {}" $(, $args)*)
        } else {
            format!("· {} comments" $(, $args)*)
        }
    };
    ("Could not load file commits: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить коммиты файлов: {}" $(, $args)*)
        } else {
            format!("Could not load file commits: {}" $(, $args)*)
        }
    };
    ("Open upstream: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Открыть upstream: {}" $(, $args)*)
        } else {
            format!("Open upstream: {}" $(, $args)*)
        }
    };
    ("{} · {} changed · {} conflict(s)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · изменено файлов: {} · конфликтов: {}" $(, $args)*)
        } else {
            format!("{} · {} changed · {} conflict(s)" $(, $args)*)
        }
    };
    ("{} · {} changed file(s)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · изменено файлов: {}" $(, $args)*)
        } else {
            format!("{} · {} changed file(s)" $(, $args)*)
        }
    };
    ("Could not open folder: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось открыть папку: {}" $(, $args)*)
        } else {
            format!("Could not open folder: {}" $(, $args)*)
        }
    };
    ("by {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("автор: {}" $(, $args)*)
        } else {
            format!("by {}" $(, $args)*)
        }
    };
    ("Checks finished for #{}: {} passed, {} failed." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Проверки для #{} завершены: {} успешно, {} с ошибкой." $(, $args)*)
        } else {
            format!("Checks finished for #{}: {} passed, {} failed." $(, $args)*)
        }
    };
    ("Checks passed for #{}: {} passed." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Проверки для #{} пройдены: {} успешно." $(, $args)*)
        } else {
            format!("Checks passed for #{}: {} passed." $(, $args)*)
        }
    };
    ("{} is bound to {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} назначено на {}" $(, $args)*)
        } else {
            format!("{} is bound to {}" $(, $args)*)
        }
    };
    ("Could not load reactions: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить реакции: {}" $(, $args)*)
        } else {
            format!("Could not load reactions: {}" $(, $args)*)
        }
    };
    ("Could not load reviewers: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить ревьюеров: {}" $(, $args)*)
        } else {
            format!("Could not load reviewers: {}" $(, $args)*)
        }
    };
    ("Remove reviewer {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Убрать ревьюера {}" $(, $args)*)
        } else {
            format!("Remove reviewer {}" $(, $args)*)
        }
    };
    ("Failed to update reviewers: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить ревьюеров: {}" $(, $args)*)
        } else {
            format!("Failed to update reviewers: {}" $(, $args)*)
        }
    };
    ("Failed to delete comment: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось удалить комментарий: {}" $(, $args)*)
        } else {
            format!("Failed to delete comment: {}" $(, $args)*)
        }
    };
    ("Could not update reaction: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить реакцию: {}" $(, $args)*)
        } else {
            format!("Could not update reaction: {}" $(, $args)*)
        }
    };
    ("{} (current)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} (текущая)" $(, $args)*)
        } else {
            format!("{} (current)" $(, $args)*)
        }
    };
    ("{} · {} conflict(s)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · конфликтов: {}" $(, $args)*)
        } else {
            format!("{} · {} conflict(s)" $(, $args)*)
        }
    };
    ("Could not open link: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось открыть ссылку: {}" $(, $args)*)
        } else {
            format!("Could not open link: {}" $(, $args)*)
        }
    };
    ("Unmuted notifications from {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Уведомления от {} снова включены." $(, $args)*)
        } else {
            format!("Unmuted notifications from {}." $(, $args)*)
        }
    };
    ("Muted notifications from {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Уведомления от {} отключены." $(, $args)*)
        } else {
            format!("Muted notifications from {}." $(, $args)*)
        }
    };
    ("{} muted or snoozed notifications hidden." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Скрыто уведомлений (отключённые или отложенные): {}." $(, $args)*)
        } else {
            format!("{} muted or snoozed notifications hidden." $(, $args)*)
        }
    };
    ("Jobs ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Задачи ({})" $(, $args)*)
        } else {
            format!("Jobs ({})" $(, $args)*)
        }
    };
    ("CI action failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ошибка действия с CI: {}" $(, $args)*)
        } else {
            format!("CI action failed: {}" $(, $args)*)
        }
    };
    ("Changed files ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Изменённые файлы ({})" $(, $args)*)
        } else {
            format!("Changed files ({})" $(, $args)*)
        }
    };
    ("Could not load check logs: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить логи проверок: {}" $(, $args)*)
        } else {
            format!("Could not load check logs: {}" $(, $args)*)
        }
    };
    ("Searching as @{} on {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Поиск от @{} на {}" $(, $args)*)
        } else {
            format!("Searching as @{} on {}" $(, $args)*)
        }
    };
    ("Found {} matches for \"{}\"." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Найдено {} совпадений по запросу \"{}\"." $(, $args)*)
        } else {
            format!("Found {} matches for \"{}\"." $(, $args)*)
        }
    };
    ("Editing {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Редактирование {}" $(, $args)*)
        } else {
            format!("Editing {}" $(, $args)*)
        }
    };
    ("Committed change to {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Изменение {} закоммичено" $(, $args)*)
        } else {
            format!("Committed change to {}" $(, $args)*)
        }
    };
    ("On branch {} · {} changed file(s) · remotes: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ветка {} · изменённых файлов: {} · remotes: {}" $(, $args)*)
        } else {
            format!("On branch {} · {} changed file(s) · remotes: {}" $(, $args)*)
        }
    };
    ("React with {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Реакция {}" $(, $args)*)
        } else {
            format!("React with {}" $(, $args)*)
        }
    };
    ("{} notifications hidden by the current search." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Скрыто текущим поиском: {} уведомлений." $(, $args)*)
        } else {
            format!("{} notifications hidden by the current search." $(, $args)*)
        }
    };
    ("{} unread notifications" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} непрочитанных уведомлений" $(, $args)*)
        } else {
            format!("{} unread notifications" $(, $args)*)
        }
    };
    ("{} selected" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Выбрано: {}" $(, $args)*)
        } else {
            format!("{} selected" $(, $args)*)
        }
    };
    ("{} unread" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} непрочитанных" $(, $args)*)
        } else {
            format!("{} unread" $(, $args)*)
        }
    };
    ("Showing the first {} of {} lines. Open on forge to see the whole file." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показаны первые {} из {} строк. Откройте на forge, чтобы увидеть файл целиком." $(, $args)*)
        } else {
            format!("Showing the first {} of {} lines. Open on forge to see the whole file." $(, $args)*)
        }
    };
    ("Could not load more {}: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить ещё {}: {}" $(, $args)*)
        } else {
            format!("Could not load more {}: {}" $(, $args)*)
        }
    };
    ("Diff truncated: showing the first {} of {} lines. Open on forge to see the rest." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Diff обрезан: показаны первые {} из {} строк. Откройте на forge, чтобы увидеть остальное." $(, $args)*)
        } else {
            format!("Diff truncated: showing the first {} of {} lines. Open on forge to see the rest." $(, $args)*)
        }
    };
    ("Checks · {}/{} passing" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Проверки · {}/{} успешно" $(, $args)*)
        } else {
            format!("Checks · {}/{} passing" $(, $args)*)
        }
    };
    ("Review threads · {} unresolved of {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ветки ревью · {} не решено из {}" $(, $args)*)
        } else {
            format!("Review threads · {} unresolved of {}" $(, $args)*)
        }
    };
    ("{}: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{}: {}" $(, $args)*)
        } else {
            format!("{}: {}" $(, $args)*)
        }
    };
    ("loading {}…" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("загрузка {}…" $(, $args)*)
        } else {
            format!("loading {}…" $(, $args)*)
        }
    };
    ("{} is now {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} теперь {}." $(, $args)*)
        } else {
            format!("{} is now {}." $(, $args)*)
        }
    };
    ("{} is already assigned to {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} уже назначено на {}." $(, $args)*)
        } else {
            format!("{} is already assigned to {}." $(, $args)*)
        }
    };
    (" · {} paused" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!(" · {} на паузе" $(, $args)*)
        } else {
            format!(" · {} paused" $(, $args)*)
        }
    };
    (" · {} queued" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!(" · {} в очереди" $(, $args)*)
        } else {
            format!(" · {} queued" $(, $args)*)
        }
    };
    ("#{} {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("#{} {}" $(, $args)*)
        } else {
            format!("#{} {}" $(, $args)*)
        }
    };
    ("+{}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("+{}" $(, $args)*)
        } else {
            format!("+{}" $(, $args)*)
        }
    };
    ("-{}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("-{}" $(, $args)*)
        } else {
            format!("-{}" $(, $args)*)
        }
    };
    ("@{} · {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("@{} · {}" $(, $args)*)
        } else {
            format!("@{} · {}" $(, $args)*)
        }
    };
    ("Activity timeline unavailable: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Хронология недоступна: {}" $(, $args)*)
        } else {
            format!("Activity timeline unavailable: {}" $(, $args)*)
        }
    };
    ("All accounts · {} connected · {} loaded repositories" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Все аккаунты · подключено {} · загружено {} репозиториев" $(, $args)*)
        } else {
            format!("All accounts · {} connected · {} loaded repositories" $(, $args)*)
        }
    };
    ("All {} commits loaded." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загружены все {} коммитов." $(, $args)*)
        } else {
            format!("All {} commits loaded." $(, $args)*)
        }
    };
    ("Checks unavailable: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Проверки недоступны: {}" $(, $args)*)
        } else {
            format!("Checks unavailable: {}" $(, $args)*)
        }
    };
    ("Comments ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Комментарии ({})" $(, $args)*)
        } else {
            format!("Comments ({})" $(, $args)*)
        }
    };
    ("Commits ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Коммиты ({})" $(, $args)*)
        } else {
            format!("Commits ({})" $(, $args)*)
        }
    };
    ("Connect an account for {} to open {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Подключите аккаунт для {}, чтобы открыть {}." $(, $args)*)
        } else {
            format!("Connect an account for {} to open {}." $(, $args)*)
        }
    };
    ("Connected to {} as @{}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Подключено к {} как @{}" $(, $args)*)
        } else {
            format!("Connected to {} as @{}" $(, $args)*)
        }
    };
    ("Copy repository link ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Копировать ссылку на репозиторий ({})" $(, $args)*)
        } else {
            format!("Copy repository link ({})" $(, $args)*)
        }
    };
    ("Could not create repository: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось создать репозиторий: {}" $(, $args)*)
        } else {
            format!("Could not create repository: {}" $(, $args)*)
        }
    };
    ("Could not delete repository: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось удалить репозиторий: {}" $(, $args)*)
        } else {
            format!("Could not delete repository: {}" $(, $args)*)
        }
    };
    ("Could not fork repository: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось сделать форк: {}" $(, $args)*)
        } else {
            format!("Could not fork repository: {}" $(, $args)*)
        }
    };
    ("Could not load assignees: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить исполнителей: {}" $(, $args)*)
        } else {
            format!("Could not load assignees: {}" $(, $args)*)
        }
    };
    ("Could not load changed files: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить изменённые файлы: {}" $(, $args)*)
        } else {
            format!("Could not load changed files: {}" $(, $args)*)
        }
    };
    ("Could not load comments: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить комментарии: {}" $(, $args)*)
        } else {
            format!("Could not load comments: {}" $(, $args)*)
        }
    };
    ("Could not load commit: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить коммит: {}" $(, $args)*)
        } else {
            format!("Could not load commit: {}" $(, $args)*)
        }
    };
    ("Could not load commits: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить коммиты: {}" $(, $args)*)
        } else {
            format!("Could not load commits: {}" $(, $args)*)
        }
    };
    ("Could not load file: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить файл: {}" $(, $args)*)
        } else {
            format!("Could not load file: {}" $(, $args)*)
        }
    };
    ("Could not load history: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить историю: {}" $(, $args)*)
        } else {
            format!("Could not load history: {}" $(, $args)*)
        }
    };
    ("Could not load image: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить изображение: {}" $(, $args)*)
        } else {
            format!("Could not load image: {}" $(, $args)*)
        }
    };
    ("Could not load issues: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить issues: {}" $(, $args)*)
        } else {
            format!("Could not load issues: {}" $(, $args)*)
        }
    };
    ("Could not load items: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить элементы: {}" $(, $args)*)
        } else {
            format!("Could not load items: {}" $(, $args)*)
        }
    };
    ("Could not load labels: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить метки: {}" $(, $args)*)
        } else {
            format!("Could not load labels: {}" $(, $args)*)
        }
    };
    ("Could not load milestones: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить вехи: {}" $(, $args)*)
        } else {
            format!("Could not load milestones: {}" $(, $args)*)
        }
    };
    ("Could not load more issues: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить ещё issues: {}" $(, $args)*)
        } else {
            format!("Could not load more issues: {}" $(, $args)*)
        }
    };
    ("Could not load more pull requests: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить ещё pull requests: {}" $(, $args)*)
        } else {
            format!("Could not load more pull requests: {}" $(, $args)*)
        }
    };
    ("Could not load profile: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить профиль: {}" $(, $args)*)
        } else {
            format!("Could not load profile: {}" $(, $args)*)
        }
    };
    ("Could not load pull request commits: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить коммиты pull request: {}" $(, $args)*)
        } else {
            format!("Could not load pull request commits: {}" $(, $args)*)
        }
    };
    ("Could not load pull requests: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить pull requests: {}" $(, $args)*)
        } else {
            format!("Could not load pull requests: {}" $(, $args)*)
        }
    };
    ("Could not load releases: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить релизы: {}" $(, $args)*)
        } else {
            format!("Could not load releases: {}" $(, $args)*)
        }
    };
    ("Could not load repository: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить репозиторий: {}" $(, $args)*)
        } else {
            format!("Could not load repository: {}" $(, $args)*)
        }
    };
    ("Could not load reviews: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось загрузить ревью: {}" $(, $args)*)
        } else {
            format!("Could not load reviews: {}" $(, $args)*)
        }
    };
    ("Could not update review thread: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить ветку ревью: {}" $(, $args)*)
        } else {
            format!("Could not update review thread: {}" $(, $args)*)
        }
    };
    ("Could not update star: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось изменить звезду: {}" $(, $args)*)
        } else {
            format!("Could not update star: {}" $(, $args)*)
        }
    };
    ("Could not update watch: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось изменить подписку: {}" $(, $args)*)
        } else {
            format!("Could not update watch: {}" $(, $args)*)
        }
    };
    ("Created repository {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Репозиторий {} создан." $(, $args)*)
        } else {
            format!("Created repository {}." $(, $args)*)
        }
    };
    ("Creating repository {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Создание репозитория {}..." $(, $args)*)
        } else {
            format!("Creating repository {}..." $(, $args)*)
        }
    };
    ("Default branch: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ветка по умолчанию: {}" $(, $args)*)
        } else {
            format!("Default branch: {}" $(, $args)*)
        }
    };
    ("Demo profile for @{}. Click a repository below to open it in Jigit." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Демо-профиль @{}. Нажмите на репозиторий ниже, чтобы открыть его в Jigit." $(, $args)*)
        } else {
            format!("Demo profile for @{}. Click a repository below to open it in Jigit." $(, $args)*)
        }
    };
    ("Download failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ошибка загрузки: {}" $(, $args)*)
        } else {
            format!("Download failed: {}" $(, $args)*)
        }
    };
    ("Downloading {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загрузка {}..." $(, $args)*)
        } else {
            format!("Downloading {}..." $(, $args)*)
        }
    };
    ("Enter code {} at {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Введите код {} на {}" $(, $args)*)
        } else {
            format!("Enter code {} at {}" $(, $args)*)
        }
    };
    ("Failed to create PR: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось создать PR: {}" $(, $args)*)
        } else {
            format!("Failed to create PR: {}" $(, $args)*)
        }
    };
    ("Failed to create issue: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось создать issue: {}" $(, $args)*)
        } else {
            format!("Failed to create issue: {}" $(, $args)*)
        }
    };
    ("Failed to download {}: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось скачать {}: {}" $(, $args)*)
        } else {
            format!("Failed to download {}: {}" $(, $args)*)
        }
    };
    ("Failed to mark notification read: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось отметить уведомление прочитанным: {}" $(, $args)*)
        } else {
            format!("Failed to mark notification read: {}" $(, $args)*)
        }
    };
    ("Failed to mark notifications read: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось отметить уведомления прочитанными: {}" $(, $args)*)
        } else {
            format!("Failed to mark notifications read: {}" $(, $args)*)
        }
    };
    ("Failed to merge pull request: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось слить pull request: {}" $(, $args)*)
        } else {
            format!("Failed to merge pull request: {}" $(, $args)*)
        }
    };
    ("Failed to post comment: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось отправить комментарий: {}" $(, $args)*)
        } else {
            format!("Failed to post comment: {}" $(, $args)*)
        }
    };
    ("Failed to remove token: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось удалить токен: {}" $(, $args)*)
        } else {
            format!("Failed to remove token: {}" $(, $args)*)
        }
    };
    ("Failed to save config: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось сохранить конфигурацию: {}" $(, $args)*)
        } else {
            format!("Failed to save config: {}" $(, $args)*)
        }
    };
    ("Failed to submit review: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось отправить ревью: {}" $(, $args)*)
        } else {
            format!("Failed to submit review: {}" $(, $args)*)
        }
    };
    ("Failed to update assignees: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить исполнителей: {}" $(, $args)*)
        } else {
            format!("Failed to update assignees: {}" $(, $args)*)
        }
    };
    ("Failed to update issue: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить issue: {}" $(, $args)*)
        } else {
            format!("Failed to update issue: {}" $(, $args)*)
        }
    };
    ("Failed to update labels: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить метки: {}" $(, $args)*)
        } else {
            format!("Failed to update labels: {}" $(, $args)*)
        }
    };
    ("Failed to update milestone: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить веху: {}" $(, $args)*)
        } else {
            format!("Failed to update milestone: {}" $(, $args)*)
        }
    };
    ("Failed to update pull request: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить pull request: {}" $(, $args)*)
        } else {
            format!("Failed to update pull request: {}" $(, $args)*)
        }
    };
    ("Forked {} to {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Форк {} создан: {}." $(, $args)*)
        } else {
            format!("Forked {} to {}." $(, $args)*)
        }
    };
    ("Found {} public repositories on connected forges." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Найдено {} публичных репозиториев на подключённых forge." $(, $args)*)
        } else {
            format!("Found {} public repositories on connected forges." $(, $args)*)
        }
    };
    ("Host: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Хост: {}" $(, $args)*)
        } else {
            format!("Host: {}" $(, $args)*)
        }
    };
    ("Issue #{} created." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Issue #{} создан." $(, $args)*)
        } else {
            format!("Issue #{} created." $(, $args)*)
        }
    };
    ("Issues ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Issues ({})" $(, $args)*)
        } else {
            format!("Issues ({})" $(, $args)*)
        }
    };
    ("Joined {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Присоединился {}" $(, $args)*)
        } else {
            format!("Joined {}" $(, $args)*)
        }
    };
    ("Loading items for {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загрузка элементов для {}..." $(, $args)*)
        } else {
            format!("Loading items for {}..." $(, $args)*)
        }
    };
    ("Loading more {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загрузка {}..." $(, $args)*)
        } else {
            format!("Loading more {}..." $(, $args)*)
        }
    };
    ("Loading repositories for {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загрузка репозиториев для {}..." $(, $args)*)
        } else {
            format!("Loading repositories for {}..." $(, $args)*)
        }
    };
    ("Loading {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загрузка {}..." $(, $args)*)
        } else {
            format!("Loading {}..." $(, $args)*)
        }
    };
    ("Local git: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Локальный git: {}" $(, $args)*)
        } else {
            format!("Local git: {}" $(, $args)*)
        }
    };
    ("Milestone: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Веха: {}" $(, $args)*)
        } else {
            format!("Milestone: {}" $(, $args)*)
        }
    };
    ("No {} loaded yet." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} ещё не загружены." $(, $args)*)
        } else {
            format!("No {} loaded yet." $(, $args)*)
        }
    };
    ("OAuth token expires {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("OAuth-токен истекает {}" $(, $args)*)
        } else {
            format!("OAuth token expires {}" $(, $args)*)
        }
    };
    ("OAuth token refresh failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Не удалось обновить OAuth-токен: {}" $(, $args)*)
        } else {
            format!("OAuth token refresh failed: {}" $(, $args)*)
        }
    };
    ("Oh, hi {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Привет, {}!" $(, $args)*)
        } else {
            format!("Oh, hi {}" $(, $args)*)
        }
    };
    ("On branch {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("В ветке {}" $(, $args)*)
        } else {
            format!("On branch {}" $(, $args)*)
        }
    };
    ("Open directory {} in Jigit" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Открыть папку {} в Jigit" $(, $args)*)
        } else {
            format!("Open directory {} in Jigit" $(, $args)*)
        }
    };
    ("Open this URL in your browser: {} ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Откройте этот URL в браузере: {} ({})" $(, $args)*)
        } else {
            format!("Open this URL in your browser: {} ({})" $(, $args)*)
        }
    };
    ("Open {} in Jigit" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Открыть {} в Jigit" $(, $args)*)
        } else {
            format!("Open {} in Jigit" $(, $args)*)
        }
    };
    ("Opening {} on {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Открытие {} на {}..." $(, $args)*)
        } else {
            format!("Opening {} on {}..." $(, $args)*)
        }
    };
    ("Pull request #{} created." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Pull request #{} создан." $(, $args)*)
        } else {
            format!("Pull request #{} created." $(, $args)*)
        }
    };
    ("Pull requests ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Pull requests ({})" $(, $args)*)
        } else {
            format!("Pull requests ({})" $(, $args)*)
        }
    };
    ("Queued resume for {}..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Продолжение {} поставлено в очередь..." $(, $args)*)
        } else {
            format!("Queued resume for {}..." $(, $args)*)
        }
    };
    ("Read {} in Jigit" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Читать {} в Jigit" $(, $args)*)
        } else {
            format!("Read {} in Jigit" $(, $args)*)
        }
    };
    ("Register redirect URI: http://127.0.0.1:{}/callback" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Зарегистрируйте redirect URI: http://127.0.0.1:{}/callback" $(, $args)*)
        } else {
            format!("Register redirect URI: http://127.0.0.1:{}/callback" $(, $args)*)
        }
    };
    ("Release action failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ошибка действия с релизом: {}" $(, $args)*)
        } else {
            format!("Release action failed: {}" $(, $args)*)
        }
    };
    ("Releases ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Релизы ({})" $(, $args)*)
        } else {
            format!("Releases ({})" $(, $args)*)
        }
    };
    ("Remote '{}' is not configured (available: {})." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Remote '{}' не настроен (доступны: {})." $(, $args)*)
        } else {
            format!("Remote '{}' is not configured (available: {})." $(, $args)*)
        }
    };
    ("Remotes: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Remote: {}" $(, $args)*)
        } else {
            format!("Remotes: {}" $(, $args)*)
        }
    };
    ("Repository link copied: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ссылка на репозиторий скопирована: {}" $(, $args)*)
        } else {
            format!("Repository link copied: {}" $(, $args)*)
        }
    };
    ("Repository search failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ошибка поиска репозиториев: {}" $(, $args)*)
        } else {
            format!("Repository search failed: {}" $(, $args)*)
        }
    };
    ("Repository {} deleted." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Репозиторий {} удалён." $(, $args)*)
        } else {
            format!("Repository {} deleted." $(, $args)*)
        }
    };
    ("Review submitted on #{}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ревью отправлено на #{}." $(, $args)*)
        } else {
            format!("Review submitted on #{}." $(, $args)*)
        }
    };
    ("Review threads unavailable: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ветки ревью недоступны: {}" $(, $args)*)
        } else {
            format!("Review threads unavailable: {}" $(, $args)*)
        }
    };
    ("Reviews ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ревью ({})" $(, $args)*)
        } else {
            format!("Reviews ({})" $(, $args)*)
        }
    };
    ("Saved {} to {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Сохранено {} в {}" $(, $args)*)
        } else {
            format!("Saved {} to {}" $(, $args)*)
        }
    };
    ("Scopes: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Права: {}" $(, $args)*)
        } else {
            format!("Scopes: {}" $(, $args)*)
        }
    };
    ("Scopes: {} · missing: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Права: {} · не хватает: {}" $(, $args)*)
        } else {
            format!("Scopes: {} · missing: {}" $(, $args)*)
        }
    };
    ("Search failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ошибка поиска: {}" $(, $args)*)
        } else {
            format!("Search failed: {}" $(, $args)*)
        }
    };
    ("Searching connected forges for \"{}\"..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Поиск на подключённых forge: \"{}\"..." $(, $args)*)
        } else {
            format!("Searching connected forges for \"{}\"..." $(, $args)*)
        }
    };
    ("Showing the first {} of {} lines. Open on forge to see the whole file." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показаны первые {} из {} строк. Откройте на forge, чтобы увидеть файл целиком." $(, $args)*)
        } else {
            format!("Showing the first {} of {} lines. Open on forge to see the whole file." $(, $args)*)
        }
    };
    ("Showing the latest {} commits" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показаны последние {} коммитов" $(, $args)*)
        } else {
            format!("Showing the latest {} commits" $(, $args)*)
        }
    };
    ("Showing {} of {} loaded issues" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показано {} из {} загруженных issues" $(, $args)*)
        } else {
            format!("Showing {} of {} loaded issues" $(, $args)*)
        }
    };
    ("Showing {} of {} loaded pull requests" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показано {} из {} загруженных pull requests" $(, $args)*)
        } else {
            format!("Showing {} of {} loaded pull requests" $(, $args)*)
        }
    };
    ("Showing {} of {} loaded repositories" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Показано {} из {} загруженных репозиториев" $(, $args)*)
        } else {
            format!("Showing {} of {} loaded repositories" $(, $args)*)
        }
    };
    ("Star · {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Звезда · {}" $(, $args)*)
        } else {
            format!("Star · {}" $(, $args)*)
        }
    };
    ("Starred · {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("В избранном · {}" $(, $args)*)
        } else {
            format!("Starred · {}" $(, $args)*)
        }
    };
    ("Stopped tracking {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Отслеживание {} остановлено." $(, $args)*)
        } else {
            format!("Stopped tracking {}." $(, $args)*)
        }
    };
    ("Sync failed: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Ошибка синхронизации: {}" $(, $args)*)
        } else {
            format!("Sync failed: {}" $(, $args)*)
        }
    };
    ("Synced {} repositories." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Синхронизировано {} репозиториев." $(, $args)*)
        } else {
            format!("Synced {} repositories." $(, $args)*)
        }
    };
    ("Synced {} repositories; {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Синхронизировано {} репозиториев; {}" $(, $args)*)
        } else {
            format!("Synced {} repositories; {}" $(, $args)*)
        }
    };
    ("Syncing {} in the background..." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Фоновая синхронизация {}..." $(, $args)*)
        } else {
            format!("Syncing {} in the background..." $(, $args)*)
        }
    };
    ("Theme changed to {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Тема изменена на {}." $(, $args)*)
        } else {
            format!("Theme changed to {}." $(, $args)*)
        }
    };
    ("Tracking {}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Отслеживание {} включено." $(, $args)*)
        } else {
            format!("Tracking {}." $(, $args)*)
        }
    };
    ("Upstream: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Upstream: {}" $(, $args)*)
        } else {
            format!("Upstream: {}" $(, $args)*)
        }
    };
    ("View {}'s profile" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Профиль {}" $(, $args)*)
        } else {
            format!("View {}'s profile" $(, $args)*)
        }
    };
    ("View {}'s profile and repositories" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Профиль {} и его репозитории" $(, $args)*)
        } else {
            format!("View {}'s profile and repositories" $(, $args)*)
        }
    };
    ("Welcome to your {} workspace on {}. Use the tabs on the left to browse repositories, follow issues and pull requests, and triage notifications." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Добро пожаловать в {} workspace на {}. Используйте вкладки слева, чтобы смотреть репозитории, issues, pull requests и уведомления." $(, $args)*)
        } else {
            format!("Welcome to your {} workspace on {}. Use the tabs on the left to browse repositories, follow issues and pull requests, and triage notifications." $(, $args)*)
        }
    };
    ("for \"{}\"" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("для \"{}\"" $(, $args)*)
        } else {
            format!("for \"{}\"" $(, $args)*)
        }
    };
    ("fork of {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("форк {}" $(, $args)*)
        } else {
            format!("fork of {}" $(, $args)*)
        }
    };
    ("from {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("из {}" $(, $args)*)
        } else {
            format!("from {}" $(, $args)*)
        }
    };
    ("line {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("строка {}" $(, $args)*)
        } else {
            format!("line {}" $(, $args)*)
        }
    };
    ("loading {}…" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("загрузка {}…" $(, $args)*)
        } else {
            format!("loading {}…" $(, $args)*)
        }
    };
    ("release {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("релиз {}" $(, $args)*)
        } else {
            format!("release {}" $(, $args)*)
        }
    };
    ("{} ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} ({})" $(, $args)*)
        } else {
            format!("{} ({})" $(, $args)*)
        }
    };
    ("{} account(s)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} аккаунт(ов)" $(, $args)*)
        } else {
            format!("{} account(s)" $(, $args)*)
        }
    };
    ("{} across all accounts" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} по всем аккаунтам" $(, $args)*)
        } else {
            format!("{} across all accounts" $(, $args)*)
        }
    };
    ("{} changed {} · +{} -{}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} изменено {} · +{} -{}" $(, $args)*)
        } else {
            format!("{} changed {} · +{} -{}" $(, $args)*)
        }
    };
    ("{} comments" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} комментариев" $(, $args)*)
        } else {
            format!("{} comments" $(, $args)*)
        }
    };
    ("{} commits loaded on {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загружено {} коммитов в {}" $(, $args)*)
        } else {
            format!("{} commits loaded on {}" $(, $args)*)
        }
    };
    ("{} commits on {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} коммитов в {}" $(, $args)*)
        } else {
            format!("{} commits on {}" $(, $args)*)
        }
    };
    ("{} contributions in the last year" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} вклад за последний год" $(, $args)*)
        } else {
            format!("{} contributions in the last year" $(, $args)*)
        }
    };
    ("{} files changed" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} изменённых файлов" $(, $args)*)
        } else {
            format!("{} files changed" $(, $args)*)
        }
    };
    ("{} followers" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} подписчиков" $(, $args)*)
        } else {
            format!("{} followers" $(, $args)*)
        }
    };
    ("{} following" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} подписок" $(, $args)*)
        } else {
            format!("{} following" $(, $args)*)
        }
    };
    ("{} forks" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} форков" $(, $args)*)
        } else {
            format!("{} forks" $(, $args)*)
        }
    };
    ("{} issues" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} issues" $(, $args)*)
        } else {
            format!("{} issues" $(, $args)*)
        }
    };
    ("{} loaded" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} загружено" $(, $args)*)
        } else {
            format!("{} loaded" $(, $args)*)
        }
    };
    ("{} min" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} мин" $(, $args)*)
        } else {
            format!("{} min" $(, $args)*)
        }
    };
    ("{} of {} commits loaded on {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("Загружено {} из {} коммитов в {}" $(, $args)*)
        } else {
            format!("{} of {} commits loaded on {}" $(, $args)*)
        }
    };
    ("{} public" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} публичных" $(, $args)*)
        } else {
            format!("{} public" $(, $args)*)
        }
    };
    ("{} repos · {} followers · {} following" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} репозиториев · {} подписчиков · {} подписок" $(, $args)*)
        } else {
            format!("{} repos · {} followers · {} following" $(, $args)*)
        }
    };
    ("{} repositories" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} репозиториев" $(, $args)*)
        } else {
            format!("{} repositories" $(, $args)*)
        }
    };
    ("{} stars" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} звёзд" $(, $args)*)
        } else {
            format!("{} stars" $(, $args)*)
        }
    };
    ("{} stars · {} forks · {} issues" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} звёзд · {} форков · {} issues" $(, $args)*)
        } else {
            format!("{} stars · {} forks · {} issues" $(, $args)*)
        }
    };
    ("{} total · {} active" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} всего · {} активно" $(, $args)*)
        } else {
            format!("{} total · {} active" $(, $args)*)
        }
    };
    ("{} tracked repositories" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} отслеживаемых репозиториев" $(, $args)*)
        } else {
            format!("{} tracked repositories" $(, $args)*)
        }
    };
    ("{} uncommitted" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} незакоммиченных изменений" $(, $args)*)
        } else {
            format!("{} uncommitted" $(, $args)*)
        }
    };
    ("{} unread notifications" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} непрочитанных уведомлений" $(, $args)*)
        } else {
            format!("{} unread notifications" $(, $args)*)
        }
    };
    ("{} · @{} on {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · @{} на {}" $(, $args)*)
        } else {
            format!("{} · @{} on {}" $(, $args)*)
        }
    };
    ("{} · saved automatically" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · сохраняется автоматически" $(, $args)*)
        } else {
            format!("{} · saved automatically" $(, $args)*)
        }
    };
    ("{} · {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · {}" $(, $args)*)
        } else {
            format!("{} · {}" $(, $args)*)
        }
    };
    ("{} · {} ({})" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · {} ({})" $(, $args)*)
        } else {
            format!("{} · {} ({})" $(, $args)*)
        }
    };
    ("{} · {} -> {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · {} → {}" $(, $args)*)
        } else {
            format!("{} · {} -> {}" $(, $args)*)
        }
    };
    ("{} · {} downloads" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} · {} загрузок" $(, $args)*)
        } else {
            format!("{} · {} downloads" $(, $args)*)
        }
    };
    ("{}." $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{}." $(, $args)*)
        } else {
            format!("{}." $(, $args)*)
        }
    };
    ("{}/s" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{}/с" $(, $args)*)
        } else {
            format!("{}/s" $(, $args)*)
        }
    };
    ("{}: {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{}: {}" $(, $args)*)
        } else {
            format!("{}: {}" $(, $args)*)
        }
    };
    ("{}: {} event(s)" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{}: {} событий" $(, $args)*)
        } else {
            format!("{}: {} event(s)" $(, $args)*)
        }
    };
    ("{}:{}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{}:{}" $(, $args)*)
        } else {
            format!("{}:{}" $(, $args)*)
        }
    };
    ("{}d ago" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} дн назад" $(, $args)*)
        } else {
            format!("{}d ago" $(, $args)*)
        }
    };
    ("{}h ago" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} ч назад" $(, $args)*)
        } else {
            format!("{}h ago" $(, $args)*)
        }
    };
    ("{}m ago" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} мин назад" $(, $args)*)
        } else {
            format!("{}m ago" $(, $args)*)
        }
    };
    ("{}s" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("{} с" $(, $args)*)
        } else {
            format!("{}s" $(, $args)*)
        }
    };
    ("· {}" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("· {}" $(, $args)*)
        } else {
            format!("· {}" $(, $args)*)
        }
    };
    ("· {} forks" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("· {} форков" $(, $args)*)
        } else {
            format!("· {} forks" $(, $args)*)
        }
    };
    ("· {} issues" $(, $args:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Language::Russian {
            format!("· {} issues" $(, $args)*)
        } else {
            format!("· {} issues" $(, $args)*)
        }
    };
    ($lit:literal $(, $args:expr)* $(,)?) => {
        format!($lit $(, $args)*)
    };
}

fn russian(text: &str) -> Option<&'static str> {
    Some(match text {
        "+ Add account" => "+ Добавить аккаунт",
        "< Back" => "← Назад",
        "A concise, descriptive title" => "Краткий понятный заголовок",
        "ACCOUNTS" => "АККАУНТЫ",
        "Account" => "Аккаунт",
        "Accounts" => "Аккаунты",
        "Active" => "Активна",
        "Activity" => "Активность",
        "Add a comment" => "Добавить комментарий",
        "Add an account" => "Добавить аккаунт",
        "Add an inline review comment to this file" => "Добавить построчный комментарий к файлу",
        "Add inline comment" => "Добавить комментарий",
        "Add to review" => "Добавить в ревью",
        "All accounts" => "Все аккаунты",
        "All forges" => "Все forge",
        "All statuses" => "Все статусы",
        "Appearance and interface preferences for this device." => {
            "Внешний вид и настройки интерфейса на этом устройстве."
        }
        "Applying release change..." => "Применение изменений релиза...",
        "Assets" => "Ассеты",
        "Assigned to" => "Назначено на",
        "Assignees" => "Исполнители",
        "Attach file..." => "Прикрепить файл...",
        "Auto-refresh interval" => "Интервал автообновления",
        "Back" => "Назад",
        "Base branch" => "Базовая ветка",
        "Branch" => "Ветка",
        "Browse all" => "Обзор всех",
        "Cache size (MiB)" => "Размер кэша (МиБ)",
        "Cancel" => "Отмена",
        "Cancel download" => "Отменить загрузку",
        "Cancelled" => "Отменено",
        "Change" => "Изменить",
        "Checks" => "Проверки",
        "Clear" => "Очистить",
        "Clear filters" => "Сбросить фильтры",
        "Clear finished" => "Очистить завершённые",
        "Close" => "Закрыть",
        "Closed" => "Закрыто",
        "Closed issues" => "Закрытые issues",
        "Code" => "Код",
        "Command palette" => "Палитра команд",
        "Comment" => "Комментарий",
        "Comment on line..." => "Комментировать строку...",
        "Comment on this line..." => "Комментарий к строке...",
        "Commit" => "Коммит",
        "Compose" => "Создать",
        "Confirm delete" => "Подтвердить удаление",
        "Confirm delete repository" => "Подтвердить удаление репозитория",
        "Confirm merge" => "Подтвердить слияние",
        "Connect an account" => "Подключить аккаунт",
        "Connect an account first." => "Сначала подключите аккаунт.",
        "Connect an account to create repositories." => {
            "Подключите аккаунт, чтобы создавать репозитории."
        }
        "Continue downloading from where it stopped" => "Продолжить загрузку с места остановки",
        "Copy" => "Копировать",
        "Copy current repository link" => "Копировать ссылку на репозиторий",
        "Copy file contents" => "Скопировать содержимое файла",
        "Copy link" => "Копировать ссылку",
        "Could not load metadata" => "Не удалось загрузить метаданные",
        "Create" => "Создать",
        "Create a repository on one of your connected accounts" => {
            "Создать репозиторий в подключённом аккаунте"
        }
        "Create an issue or pull request" => "Создать issue или pull request",
        "Create repository" => "Создать репозиторий",
        "Created in this session" => "Создано в этой сессии",
        "Creating..." => "Создание...",
        "DEMO" => "ДЕМО",
        "Dashboard" => "Дашборд",
        "Delete" => "Удалить",
        "Delete repository" => "Удалить репозиторий",
        "Delete the partial file" => "Удалить частичный файл",
        "Delete this release and its assets" => "Удалить релиз и его ассеты",
        "Description" => "Описание",
        "Desktop notifications for new unread items" => {
            "Уведомления на рабочем столе о новых непрочитанных"
        }
        "Details" => "Подробнее",
        "Diff preview is not available for this file." => "Diff для этого файла недоступен.",
        "Download asset into your Downloads folder" => "Скачать ассет в папку загрузок",
        "Download cancelled; partial file removed." => "Загрузка отменена; частичный файл удалён.",
        "Downloading" => "Загрузка",
        "Downloads" => "Загрузки",
        "Draft" => "Черновик",
        "Edit" => "Редактировать",
        "Edit this release" => "Редактировать релиз",
        "Enable Vim mode" => "Включить Vim-режим",
        "Enter a port between 1 and 65535." => "Введите порт от 1 до 65535.",
        "Enter this code on GitHub:" => "Введите этот код на GitHub:",
        "Esc can be bound too; use Cancel to stop recording." => {
            "Esc тоже можно назначить; нажмите «Отмена», чтобы остановить запись."
        }
        "Failure" => "Ошибка",
        "Fetching repositories from the forge. This can take a moment for large accounts." => {
            "Получение репозиториев с forge. Для больших аккаунтов это может занять время."
        }
        "File history" => "История файла",
        "File path" => "Путь к файлу",
        "Filter your loaded repositories, or search public repositories on connected forges." => {
            "Фильтруйте загруженные репозитории или ищите публичные на подключённых forge."
        }
        "Focus search" => "Перейти к поиску",
        "Forge" => "Forge",
        "Fork" => "Форк",
        "Fork this repository into your account" => "Сделать форк в свой аккаунт",
        "Full diff" => "Полный diff",
        "Go back (same as Escape)" => "Назад (как Escape)",
        "Go back / clear search" => "Назад / очистить поиск",
        "Go back inside the repository or return to the repository list" => {
            "Назад по репозиторию или к списку репозиториев"
        }
        "Go to Repositories" => "Перейти к репозиториям",
        "HTTP cache pages" => "Страницы HTTP-кэша",
        "Head branch" => "Ветка head",
        "History" => "История",
        "Host" => "Хост",
        "How often connected accounts refresh in the background" => {
            "Как часто подключённые аккаунты обновляются в фоне"
        }
        "Image cache entries" => "Записи кэша изображений",
        "Image cache size (MiB)" => "Размер кэша изображений (МиБ)",
        "Inline comments (optional)" => "Построчные комментарии (необязательно)",
        "Interface language" => "Язык интерфейса",
        "Issues & PRs" => "Issues и PR",
        "Keyboard shortcuts" => "Горячие клавиши",
        "Label" => "Метка",
        "Language" => "Язык",
        "Last commit" => "Последний коммит",
        "Last update" => "Последнее обновление",
        "Last updates" => "Последние обновления",
        "Latest commit unavailable" => "Последний коммит недоступен",
        "Leave Head blank for the checked-out branch." => "Оставьте Head пустым для текущей ветки.",
        "Leave a review comment for this line" => "Оставить комментарий к строке",
        "Leave a review summary..." => "Напишите резюме ревью...",
        "Less" => "Меньше",
        "Line" => "Строка",
        "Load demo workspace" => "Загрузить демо-workspace",
        "Load more commits" => "Загрузить ещё коммиты",
        "Loading account activity..." => "Загрузка активности аккаунта...",
        "Loading activity..." => "Загрузка активности...",
        "Loading assignees..." => "Загрузка исполнителей...",
        "Loading changed files..." => "Загрузка изменённых файлов...",
        "Loading checks..." => "Загрузка проверок...",
        "Loading comments..." => "Загрузка комментариев...",
        "Loading commit changes..." => "Загрузка изменений коммита...",
        "Loading commits..." => "Загрузка коммитов...",
        "Loading file history..." => "Загрузка истории файла...",
        "Loading file..." => "Загрузка файла...",
        "Loading image preview..." => "Загрузка предпросмотра изображения...",
        "Loading issues..." => "Загрузка issues...",
        "Loading labels..." => "Загрузка меток...",
        "Loading latest commit..." => "Загрузка последнего коммита...",
        "Loading metadata..." => "Загрузка метаданных...",
        "Loading milestones..." => "Загрузка вех...",
        "Loading more commits..." => "Загрузка коммитов...",
        "Loading more..." => "Загрузка...",
        "Loading profile and activity..." => "Загрузка профиля и активности...",
        "Loading profile and repositories..." => "Загрузка профиля и репозиториев...",
        "Loading pull requests..." => "Загрузка pull requests...",
        "Loading releases..." => "Загрузка релизов...",
        "Loading repositories..." => "Загрузка репозиториев...",
        "Loading repository..." => "Загрузка репозитория...",
        "Loading reviews..." => "Загрузка ревью...",
        "Loading..." => "Загрузка...",
        "Local repository path" => "Локальный путь к репозиторию",
        "Loopback redirect port" => "Порт локального редиректа",
        "Mark read" => "Отметить прочитанным",
        "Markdown is supported by both forges" => "Оба forge поддерживают Markdown",
        "Markdown release notes..." => "Markdown-описание релиза...",
        "Maximum cached API responses; 0 disables the cache" => {
            "Максимум кэшируемых ответов API; 0 отключает кэш"
        }
        "Maximum memory used by cached API response bodies" => {
            "Максимальная память под тела ответов API"
        }
        "Maximum texture memory for cached images" => "Максимальная память текстур изображений",
        "Merge method" => "Способ слияния",
        "Merge pull request..." => "Слить pull request...",
        "Merged" => "Смержено",
        "Metadata unavailable" => "Метаданные недоступны",
        "Milestone" => "Веха",
        "More" => "Больше",
        "Muted hint text" => "Подсказка",
        "Name" => "Имя",
        "Name, description or language…" => "Имя, описание или язык…",
        "Navigation" => "Навигация",
        "Neutral" => "Нейтрально",
        "New" => "Создать",
        "New issue" => "Новый issue",
        "New pull request" => "Новый pull request",
        "New release" => "Новый релиз",
        "New repository" => "Новый репозиторий",
        "No README found on this branch." => "README в этой ветке не найден.",
        "No account selected." => "Аккаунт не выбран.",
        "No activity data loaded yet." => "Данных об активности пока нет.",
        "No assignable users returned by the forge." => {
            "Forge не вернул пользователей для назначения."
        }
        "No assignees loaded yet." => "Исполнители ещё не загружены.",
        "No changed files are available for this pull request." => {
            "Нет изменённых файлов для этого pull request."
        }
        "No comments yet." => "Комментариев пока нет.",
        "No commits are available for this pull request." => "Нет коммитов для этого pull request.",
        "No commits found on this branch." => "В этой ветке нет коммитов.",
        "No commits touching this file were returned." => {
            "Коммитов, затрагивающих этот файл, не найдено."
        }
        "No description provided." => "Описание не заполнено.",
        "No downloadable assets attached to this release." => "К релизу не прикреплены ассеты.",
        "No downloads yet. Open a release and click an asset or source archive to download it." => {
            "Загрузок пока нет. Откройте релиз и нажмите на ассет или архив исходников."
        }
        "No files in this directory on the selected branch." => {
            "В этой папке нет файлов в выбранной ветке."
        }
        "No issues in this repository yet." => "В этом репозитории пока нет issues.",
        "No issues match the current search and filters." => {
            "Нет issues под текущий поиск и фильтры."
        }
        "No labels loaded yet." => "Метки ещё не загружены.",
        "No matching commands." => "Ничего не найдено.",
        "No milestones loaded yet." => "Вехи ещё не загружены.",
        "No personal access tokens configured yet." => "Токены доступа пока не настроены.",
        "No profile selected." => "Профиль не выбран.",
        "No public repositories found for this profile." => {
            "У этого профиля нет публичных репозиториев."
        }
        "No pull requests in this repository yet." => "В этом репозитории пока нет pull requests.",
        "No pull requests match the current search and filters." => {
            "Нет pull requests под текущий поиск и фильтры."
        }
        "No release notes were provided." => "Описание релиза не заполнено.",
        "No releases published yet. Use \"New release\" to publish one." => {
            "Релизов пока нет. Нажмите «Новый релиз», чтобы опубликовать первый."
        }
        "No repositories match the current filters." => "Нет репозиториев под текущие фильтры.",
        "No repository selected." => "Репозиторий не выбран.",
        "No reviews yet." => "Ревью пока нет.",
        "No timestamp" => "Нет времени",
        "No tracked repositories yet. Open Repositories and press Track on the repositories whose issues and pull requests you want to follow." => {
            "Отслеживаемых репозиториев пока нет. Откройте «Репозитории» и нажмите «Отслеживать» на нужных репозиториях."
        }
        "Notes" => "Заметки",
        "Notifications" => "Уведомления",
        "OAuth client ID" => "OAuth client ID",
        "Oh, hi!" => "Привет!",
        "One desktop client for GitHub and Codeberg." => {
            "Единый десктоп-клиент для GitHub и Codeberg."
        }
        "One inbox for GitHub and Codeberg." => "Единый инбокс для GitHub и Codeberg.",
        "Open" => "Открыть",
        "Open Dashboard" => "Открыть дашборд",
        "Open Downloads" => "Открыть загрузки",
        "Open Issues" => "Открыть issues",
        "Open Last updates" => "Открыть последние обновления",
        "Open Notifications" => "Открыть уведомления",
        "Open Pull requests" => "Открыть pull requests",
        "Open Releases tab" => "Открыть вкладку релизов",
        "Open Repositories" => "Открыть репозитории",
        "Open Settings" => "Открыть настройки",
        "Open browser again" => "Открыть браузер снова",
        "Open command palette" => "Открыть палитру команд",
        "Open commit details" => "Открыть детали коммита",
        "Open file" => "Открыть файл",
        "Open in repository" => "Открыть в репозитории",
        "Open issue" => "Открыть issue",
        "Open issues" => "Открытые issues",
        "Open on forge" => "Открыть на forge",
        "Open page" => "Открыть страницу",
        "Open profile card" => "Открыть профиль",
        "Open profile on forge" => "Открыть профиль на forge",
        "Open pull request" => "Открыть pull request",
        "Open repository" => "Открыть репозиторий",
        "Open repository code page" => "Открыть страницу кода",
        "Open repository in Jigit" => "Открыть репозиторий в Jigit",
        "Open the full commit diff page" => "Открыть полный diff коммита",
        "Open the upstream repository inside Jigit" => "Открыть исходный репозиторий в Jigit",
        "Open upstream" => "Открыть upstream",
        "Optional short description" => "Необязательное описание",
        "Or sign in through the browser" => "Или войти через браузер",
        "Pause" => "Пауза",
        "Pause and keep the partial file for resuming" => {
            "Пауза с сохранением части файла для продолжения"
        }
        "Paused" => "На паузе",
        "Pausing after the current chunk..." => "Пауза после текущего фрагмента...",
        "Pending" => "Ожидание",
        "Permanently delete this repository on the forge" => {
            "Безвозвратно удалить репозиторий на forge"
        }
        "Pre-release" => "Пре-релиз",
        "Press keys…" => "Нажмите клавиши…",
        "Primary action" => "Основное действие",
        "Private" => "Приватный",
        "Profile" => "Профиль",
        "Proxy URL" => "Прокси URL",
        "Publish a new release on the forge" => "Опубликовать новый релиз на forge",
        "Queued" => "В очереди",
        "Read this file in Jigit" => "Читать файл в Jigit",
        "Refresh" => "Обновить",
        "Refresh all" => "Обновить всё",
        "Refresh all accounts" => "Обновить все аккаунты",
        "Refresh, cache and notifications" => "Обновление, кэш и уведомления",
        "Release title" => "Название релиза",
        "Remote" => "Удалённый репозиторий (remote)",
        "Remove" => "Удалить",
        "Reopen" => "Переоткрыть",
        "Repositories" => "Репозитории",
        "Repository" => "Репозиторий",
        "Repository (owner/name)" => "Репозиторий (owner/name)",
        "Repository labels" => "Метки репозитория",
        "Reset" => "Сбросить",
        "Reset all to defaults" => "Сбросить всё по умолчанию",
        "Resume" => "Продолжить",
        "Retry" => "Повторить",
        "Retry failed" => "Повторить неудачные",
        "Retry history" => "Повторить загрузку истории",
        "Review & submit" => "Ревью и отправка",
        "Root" => "Корень",
        "Save" => "Сохранить",
        "Save assignees" => "Сохранить исполнителей",
        "Save changes" => "Сохранить изменения",
        "Save labels" => "Сохранить метки",
        "Save milestone" => "Сохранить веху",
        "Search" => "Поиск",
        "Search connected forges" => "Искать на подключённых forge",
        "Searching connected forges..." => "Поиск на подключённых forge...",
        "Search…" => "Поиск…",
        "Secondary" => "Вторичное",
        "Select this account for the Dashboard" => "Выбрать аккаунт для дашборда",
        "Settings" => "Настройки",
        "Show commits that touched this file" => "Показать коммиты, затрагивавшие файл",
        "Show folder" => "Показать папку",
        "Sort" => "Сортировка",
        "Sort by" => "Сортировка",
        "Star or unstar this repository" => "Поставить или убрать звезду",
        "Stars" => "Звёзды",
        "Status" => "Статус",
        "Stop and delete the partial file" => "Остановить и удалить частичный файл",
        "Submit review" => "Отправить ревью",
        "Success" => "Успешно",
        "Summary" => "Резюме",
        "Switch account" => "Переключить аккаунт",
        "Tag" => "Тег",
        "Theme" => "Тема",
        "This commit does not list any changed files." => "Коммит не содержит изменённых файлов.",
        "This file is empty." => "Файл пуст.",
        "This repository has no labels." => "В репозитории нет меток.",
        "This repository has no open milestones." => "В репозитории нет открытых вех.",
        "Timeline" => "Хронология",
        "Title" => "Заголовок",
        "Toggle Vim mode" => "Переключить Vim-режим",
        "Token" => "Токен",
        "Track" => "Отслеживать",
        "Track repositories" => "Отслеживаемые репозитории",
        "Tracked" => "Отслеживается",
        "Type a command or repository name..." => "Введите команду или имя репозитория...",
        "Unload demo" => "Выгрузить демо",
        "Upload" => "Загрузить",
        "Upload a local file as a release asset (up to 64 MB)" => {
            "Загрузить локальный файл как ассет релиза (до 64 МБ)"
        }
        "Use demo workspace" => "Использовать демо-workspace",
        "Verdict" => "Решение",
        "Verify & save" => "Проверить и сохранить",
        "View" => "Просмотр",
        "View commit changes" => "Посмотреть изменения коммита",
        "Vim-style scrolling keys when no text field is focused" => {
            "Vim-навигация, когда фокус не в текстовом поле"
        }
        "WORKSPACE" => "РАБОЧЕЕ ПРОСТРАНСТВО",
        "Waiting for authorization..." => "Ожидание авторизации...",
        "Watch or stop watching this repository" => "Подписаться или отписаться от обновлений",
        "Write a comment..." => "Написать комментарий...",
        "Write a review..." => "Написать ревью...",
        "applies after restart" => "применяется после перезапуска",
        "approved" => "одобрено",
        "cancelled" => "отменено",
        "changes requested" => "запрошены изменения",
        "clean" => "чисто",
        "closed" => "закрыто",
        "commented" => "прокомментировано",
        "currently off" => "сейчас выключен",
        "currently on" => "сейчас включён",
        "dir" => "папка",
        "dismissed" => "отклонено",
        "failed" => "ошибка",
        "file" => "файл",
        "fork" => "форк",
        "from" => "из",
        "merged" => "смержено",
        "minimum 30 seconds" => "минимум 30 секунд",
        "open" => "открыто",
        "draft" => "черновик",
        "issue" => "issue",
        "pull" => "pull",
        "release" => "релиз",
        "repo" => "репозиторий",
        "commit" => "коммит",
        "note" => "заметка",
        "opened by" => "создано",
        "paused" => "на паузе",
        "queued" => "в очереди",
        "Waiting for a free download slot..." => "Ожидание свободного слота загрузки...",
        "Remove this queued download" => "Убрать загрузку из очереди",
        "Parallel downloads" => "Параллельные загрузки",
        "How many release assets download at the same time" => {
            "Сколько ассетов скачивается одновременно"
        }
        "Download speed limit (KiB/s, 0 = unlimited)" => "Лимит скорости (КиБ/с, 0 = без лимита)",
        "Per-download speed cap; 0 means unlimited" => {
            "Ограничение скорости одной загрузки; 0 — без лимита"
        }
        "Interface scale" => "Масштаб интерфейса",
        "Wheel scroll speed" => "Скорость прокрутки (колесо/тачпад)",
        "Points scrolled per mouse wheel notch; touchpad scrolling scales proportionally" => {
            "Сколько пунктов прокручивается за щелчок колеса; скорость прокрутки тачпадом масштабируется пропорционально"
        }
        "Follow system light/dark theme" => "Следовать системной теме (светлая/тёмная)",
        "Zoom the whole interface; native pixel density is preserved" => {
            "Масштабирует весь интерфейс, сохраняя плотность пикселей"
        }
        "Points scrolled per mouse wheel notch" => {
            "Сколько пунктов прокручивается за щелчок колеса"
        }
        "Use the operating system appearance instead of the selected theme" => {
            "Использовать оформление ОС вместо выбранной темы"
        }
        "pending" => "ожидание",
        "pre-release" => "пре-релиз",
        "private" => "приватный",
        "saved" => "сохранено",
        "sha256 verified" => "SHA-256 проверен",
        "visible images are never evicted mid-frame" => {
            "видимые изображения не вытесняются в кадре"
        }
        "warning" => "предупреждение",
        "Recently updated" => "Недавно обновлённые",
        "Name (A-Z)" => "Имя (А–Я)",
        "Most stars" => "Больше звёзд",
        "Most forks" => "Больше форков",
        "Most open issues" => "Больше открытых issues",
        "Newest first" => "Сначала новые",
        "Oldest first" => "Сначала старые",
        "Title (A-Z)" => "Заголовок (А–Я)",
        "Account not found." => "Аккаунт не найден.",
        "Demo: updated locally (no network request)." => "Демо: обновлено локально (без сети).",
        "All" => "Все",
        "Unread" => "Непрочитанные",
        "Releases" => "Релизы",
        "Commits" => "Коммиты",
        "Issues" => "Issues",
        "Pull requests" => "Pull requests",
        "Requesting device code..." => "Запрос кода устройства...",
        "Waiting for browser authorization..." => "Ожидание подтверждения в браузере...",
        "Verifying token..." => "Проверка токена...",
        "Select an account first." => "Сначала выберите аккаунт.",
        "Submitting..." => "Отправка...",
        "Offline demo workspace loaded." => "Офлайн-демо workspace загружен.",
        "Demo workspace unloaded." => "Демо workspace выгружен.",
        "Refreshing connected accounts..." => "Обновление подключённых аккаунтов...",
        "Open a repository to copy its link." => {
            "Откройте репозиторий, чтобы скопировать его ссылку."
        }
        "Removing account..." => "Удаление аккаунта...",
        "Marking all notifications read..." => "Отметка всех уведомлений прочитанными...",
        "All notifications are already read." => "Все уведомления уже прочитаны.",
        "All notifications marked read." => "Все уведомления отмечены прочитанными.",
        "Account removed." => "Аккаунт удалён.",
        "Esc" => "Esc",
        "Updating review thread..." => "Обновление ветки ревью...",
        "Updating star..." => "Обновление звезды...",
        "Updating watch..." => "Обновление подписки...",
        "Demo: forking is unavailable offline." => "Демо: форк недоступен офлайн.",
        "Forking repository..." => "Создание форка...",
        "Demo: repository removed locally." => "Демо: репозиторий удалён локально.",
        "Deleting repository..." => "Удаление репозитория...",
        "Enter a release tag (for example v1.0.0)." => "Введите тег релиза (например v1.0.0).",
        "Demo: release saved locally." => "Демо: релиз сохранён локально.",
        "Saving release..." => "Сохранение релиза...",
        "Publishing release..." => "Публикация релиза...",
        "Demo: release removed locally." => "Демо: релиз удалён локально.",
        "Deleting release..." => "Удаление релиза...",
        "Enter the path of the file to attach." => "Введите путь к прикрепляемому файлу.",
        "Demo: asset attached locally (no upload)." => {
            "Демо: ассет прикреплён локально (без загрузки)."
        }
        "Uploading release asset..." => "Загрузка ассета релиза...",
        "Demo: labels updated locally (no network request)." => {
            "Демо: метки обновлены локально (без сети)."
        }
        "Saving labels..." => "Сохранение меток...",
        "Labels updated." => "Метки обновлены.",
        "Saving assignees..." => "Сохранение исполнителей...",
        "Saving milestone..." => "Сохранение вехи...",
        "Assignees updated." => "Исполнители обновлены.",
        "Milestone updated." => "Веха обновлена.",
        "Enter the path of the changed file." => "Введите путь к изменённому файлу.",
        "Enter a line number greater than zero." => "Введите номер строки больше нуля.",
        "Write the inline comment first." => "Сначала напишите комментарий к строке.",
        "Add a summary or at least one inline comment." => {
            "Добавьте резюме или хотя бы один построчный комментарий."
        }
        "Demo: review submitted locally." => "Демо: ревью отправлено локально.",
        "Submitting review..." => "Отправка ревью...",
        "Merging pull request..." => "Слияние pull request...",
        "Pull request merged." => "Pull request смержен.",
        "Updating item..." => "Обновление элемента...",
        "Title cannot be empty." => "Заголовок не может быть пустым.",
        "Saving changes..." => "Сохранение изменений...",
        "Demo: comment added locally." => "Демо: комментарий добавлен локально.",
        "Posting comment..." => "Отправка комментария...",
        "Comment posted." => "Комментарий отправлен.",
        "Issue updated." => "Issue обновлён.",
        "Pull request updated." => "Pull request обновлён.",
        "File contents copied." => "Содержимое файла скопировано.",
        "Loading review threads..." => "Загрузка веток ревью...",
        "resolved" => "решено",
        "unresolved" => "не решено",
        "Resolve" => "Решить",
        "Unresolve" => "Переоткрыть",
        "Enter a line number and comment text." => "Введите номер строки и текст комментария.",
        "Keyboard shortcuts reset to defaults." => "Горячие клавиши сброшены по умолчанию.",
        "Mentions" => "Упоминания",
        "Group by repository" => "Группировать по репозиторию",
        "Flat list" => "Плоский список",
        "Group notifications under their repository" => "Группировать уведомления по репозиториям",
        "Unknown repository" => "Неизвестный репозиторий",
        "Mark group read" => "Отметить группу прочитанной",
        "Mark every notification in this repository as read" => {
            "Отметить все уведомления этого репозитория прочитанными"
        }
        "mention" => "упоминание",
        "No notifications match the current filters." => "Нет уведомлений под текущие фильтры.",
        "Nothing here. You are all caught up." => "Здесь пусто. Все уведомления обработаны.",
        "Mark shown read" => "Отметить показанные прочитанными",
        "Mark all read" => "Отметить все прочитанными",
        "{} unread" => "{} непрочитанных",
        "No tracked repositories for the selected account. Switch to All accounts or track repositories from this account." => {
            "Для выбранного аккаунта нет отслеживаемых репозиториев. Переключитесь на «Все аккаунты» или добавьте репозитории здесь."
        }
        "Waiting for tracked repositories to load..." => {
            "Ожидание загрузки отслеживаемых репозиториев..."
        }
        "No tracked issues or pull requests match the search." => {
            "Нет отслеживаемых issues или pull requests по этому запросу."
        }
        "Nothing here yet." => "Здесь пока пусто.",
        "Saved searches" => "Сохранённые поиски",
        "Apply this saved search" => "Применить сохранённый поиск",
        "Remove saved search" => "Удалить сохранённый поиск",
        "Save current search" => "Сохранить текущий поиск",
        "Pin the current search query for quick access" => "Закрепить текущий поисковый запрос",
        "Search and press Save current search to pin it here." => {
            "Выполните поиск и нажмите «Сохранить текущий поиск», чтобы закрепить его здесь."
        }
        "Close selected" => "Закрыть выбранные",
        "Close every selected open item" => "Закрыть все выбранные открытые элементы",
        "Reopen selected" => "Переоткрыть выбранные",
        "Reopen every selected closed item" => "Переоткрыть все выбранные закрытые элементы",
        "Clear selection" => "Сбросить выбор",
        "Select item" => "Выбрать элемент",
        "Show Jigit" => "Показать Jigit",
        "No unread notifications" => "Нет непрочитанных уведомлений",
        "Quit Jigit" => "Выйти из Jigit",
        "Close window to tray" => "Закрывать окно в трей",
        "Keep Jigit running in the system tray when the window is closed" => {
            "Оставлять Jigit работать в системном трее при закрытии окна"
        }
        "Clear search" => "Сбросить поиск",
        "Show all notifications again" => "Снова показать все уведомления",
        "No notifications match the current search." => "Нет уведомлений под текущий поиск.",
        "Accelerated scrolling" => "Ускоренная прокрутка",
        "Speed up during fast repeated wheel notches and touchpad flicks, like macOS/Firefox" => {
            "Ускоряет прокрутку при быстрых повторных щелчках колеса и резких свайпах тачпада, как в macOS/Firefox"
        }
        "Edit comment" => "Редактировать комментарий",
        "Save comment" => "Сохранить комментарий",
        "Write a reply..." => "Напишите ответ...",
        "Send reply" => "Отправить ответ",
        "Reply" => "Ответить",
        "Reply to this review thread" => "Ответить в ветке ревью",
        "Comment text" => "Текст комментария",
        "Write a reply first." => "Сначала напишите ответ.",
        "Comment text cannot be empty." => "Текст комментария не может быть пустым.",
        "Subscribed" => "Вы подписаны",
        "Subscribe" => "Подписаться",
        "Toggle notifications for this conversation" => {
            "Включить или выключить уведомления по этому обсуждению"
        }
        "Subscribed to this conversation." => "Подписка на обсуждение включена.",
        "Unsubscribed from this conversation." => "Подписка на обсуждение отключена.",
        "Reply posted." => "Ответ отправлен.",
        "Comment updated." => "Комментарий обновлён.",
        "Demo: subscribed locally." => "Демо: подписка включена локально.",
        "Demo: unsubscribed locally." => "Демо: подписка отключена локально.",
        "Demo: reply added locally." => "Демо: ответ добавлен локально.",
        "Demo: comment updated locally." => "Демо: комментарий обновлён локально.",
        "Local working copy" => "Локальная рабочая копия",
        "inspect, pull, checkout, commit and push with git" => {
            "просмотр, pull, checkout, commit и push через git"
        }
        "Path" => "Путь",
        "Inspect" => "Проверить",
        "Pull" => "Pull",
        "Push" => "Push",
        "Checkout" => "Переключить",
        "Commit message" => "Сообщение коммита",
        "Describe your change..." => "Опишите изменение...",
        "Stage all changes and commit" => "Индексировать все изменения и закоммитить",
        "Enter a local repository path first." => "Сначала введите путь к локальному репозиторию.",
        "git pull --ff-only" => "git pull --ff-only",
        "On branch {} · {} changed file(s) · remotes: {}" => {
            "Ветка {} · изменённых файлов: {} · remotes: {}"
        }
        "Editing {}" => "Редактирование {}",
        "Commit change" => "Закоммитить изменение",
        "Committing change..." => "Коммит изменения...",
        "Enter a commit message first." => "Сначала введите сообщение коммита.",
        "Edit this file and commit the change" => "Редактировать файл и закоммитить изменение",
        "Global search" => "Глобальный поиск",
        "Search issues, pull requests and users across every connected forge." => {
            "Поиск issues, pull requests и пользователей по всем подключённым forge."
        }
        "Search issues, pull requests and users..." => {
            "Поиск issues, pull requests и пользователей..."
        }
        "Searching..." => "Поиск...",
        "Open repositories search" => "Поиск по репозиториям",
        "Search repositories on connected forges instead" => {
            "Искать репозитории на подключённых forge"
        }
        "Type a query and press Enter to search all connected accounts." => {
            "Введите запрос и нажмите Enter, чтобы искать по всем подключённым аккаунтам."
        }
        "No issues, pull requests or users matched." => {
            "Ничего не найдено среди issues, pull requests и пользователей."
        }
        "Users" => "Пользователи",
        "Other" => "Другое",
        "user" => "пользователь",
        "other" => "другое",
        "Found {} matches for \"{}\"." => "Найдено {} совпадений по запросу \"{}\".",
        "Searching {} across connected forges..." => "Поиск {} по подключённым forge...",
        "Connect an account to search forge issues and users." => {
            "Подключите аккаунт, чтобы искать issues и пользователей на forge."
        }
        "Show check logs" => "Показать логи проверок",
        "Loading check logs..." => "Загрузка логов проверок...",
        "Load output for the pull request checks" => "Загрузить вывод проверок pull request",
        "laugh" => "смешно",
        "hooray" => "ура",
        "confused" => "непонятно",
        "heart" => "сердце",
        "rocket" => "ракета",
        "eyes" => "глаза",
        "New branch" => "Новая ветка",
        "Create branch" => "Создать ветку",
        "Create and check out a new branch" => "Создать и переключиться на новую ветку",
        "Clone" => "Клонировать",
        "URL" => "URL",
        "Destination" => "Куда",
        "Clone URL and destination are required" => "Нужны URL и папка назначения",
        "Staged diff" => "Staged diff",
        "Unstaged diff" => "Unstaged diff",
        "Changed files ({})" => "Изменённые файлы ({})",
        "Diff unstaged" => "Diff без индекса",
        "Diff staged" => "Staged diff",
        "Stage all" => "Индексировать всё",
        "Unstage all" => "Убрать из индекса",
        "Stage" => "Индексировать",
        "Unstage" => "Убрать из индекса",
        "No local changes in the working tree." => "В рабочем дереве нет локальных изменений.",
        "Show diff for this file" => "Показать diff файла",
        "Could not run git" => "Не удалось запустить git",
        "git clone: {}" => "git clone: {}",
        "Jobs ({})" => "Задачи ({})",
        "Hide check logs" => "Скрыть логи проверок",
        "Rerun failed checks" => "Перезапустить упавшие проверки",
        "Re-run failed workflow jobs or pipeline jobs" => {
            "Перезапустить упавшие workflow-задачи или job’ы pipeline"
        }
        "Cancel running checks" => "Отменить выполняющиеся проверки",
        "Cancel in-progress workflow runs or pipelines" => {
            "Отменить выполняющиеся workflow-запуски или pipeline"
        }
        "Re-running failed checks..." => "Перезапуск упавших проверок...",
        "Cancelling running checks..." => "Отмена выполняющихся проверок...",
        "CI action triggered." => "Действие с CI выполнено.",
        "CI action failed: {}" => "Ошибка действия с CI: {}",
        "Could not open link: {}" => "Не удалось открыть ссылку: {}",
        "Unmuted notifications from {}." => "Уведомления от {} снова включены.",
        "Muted notifications from {}." => "Уведомления от {} отключены.",
        "Unmuted this notification thread." => "Уведомления в этом обсуждении снова включены.",
        "Muted this notification thread." => "Уведомления в этом обсуждении отключены.",
        "Snoozed for 1 hour." => "Отложено на 1 час.",
        "Snoozed for 1 day." => "Отложено на 1 день.",
        "Snoozed for 1 week." => "Отложено на 1 неделю.",
        "Notification snoozed." => "Уведомление отложено.",
        "Notification unsnoozed." => "Уведомление возвращено.",
        "j/k select · Enter open · m mark read · s snooze · x mute repository" => {
            "j/k выбор · Enter открыть · m прочитано · s отложить · x отключить репозиторий"
        }
        "Showing muted and snoozed notifications." => {
            "Показаны отключённые и отложенные уведомления."
        }
        "Hide hidden" => "Скрыть скрытые",
        "Hide muted and snoozed notifications again" => {
            "Снова скрыть отключённые и отложенные уведомления"
        }
        "{} muted or snoozed notifications hidden." => {
            "Скрыто уведомлений (отключённые или отложенные): {}."
        }
        "Show hidden" => "Показать скрытые",
        "Show muted and snoozed notifications" => "Показать отключённые и отложенные уведомления",
        "muted repo" => "репозиторий отключён",
        "muted thread" => "обсуждение отключено",
        "snoozed" => "отложено",
        "Unmute repository" => "Включить репозиторий",
        "Mute repository" => "Отключить репозиторий",
        "Unmute this thread" => "Включить это обсуждение",
        "Mute this thread" => "Отключить это обсуждение",
        "Snooze 1 hour" => "Отложить на 1 час",
        "Snooze 1 day" => "Отложить на 1 день",
        "Snooze 1 week" => "Отложить на 1 неделю",
        "Unsnooze" => "Вернуть из отложенных",
        "Search issues, pull requests, code and users across every connected forge." => {
            "Поиск issues, pull requests, кода и пользователей по всем подключённым forge."
        }
        "Search issues, pull requests, code and users..." => {
            "Поиск issues, pull requests, кода и пользователей..."
        }
        "Qualifiers: is:pr, is:issue, author:name, repo:owner/name" => {
            "Квалификаторы: is:pr, is:issue, author:name, repo:owner/name"
        }
        "Recent:" => "Недавние:",
        "Run this search again" => "Повторить этот поиск",
        "Clear history" => "Очистить историю",
        "Forget recent searches" => "Забыть недавние запросы",
        "Filters:" => "Фильтры:",
        "code" => "код",
        "No issues, pull requests, code or users matched." => {
            "Ничего не найдено среди issues, pull requests, кода и пользователей."
        }
        "inspect working tree, diff, branches, clone, fetch, pull, commit and push with git" => {
            "осмотр рабочего дерева, diff, ветки, clone, fetch, pull, commit и push через git"
        }
        "Fetch" => "Fetch",
        "git fetch --all --prune" => "git fetch --all --prune",
        "Fast-forward only" => "Только fast-forward",
        "Merge" => "Merge",
        "Rebase" => "Rebase",
        "git pull with the selected strategy" => "git pull выбранной стратегией",
        "{} (current)" => "{} (текущая)",
        "{} · {} conflict(s)" => "{} · конфликтов: {}",
        "Conflicts detected. Resolve them in your editor, then stage each resolved file." => {
            "Обнаружены конфликты. Разрешите их в редакторе, затем добавьте каждый файл в индекс."
        }
        "conflict" => "конфликт",
        "Confirm discard" => "Подтвердить сброс",
        "Discard" => "Сбросить",
        "Discard worktree changes for this file (cannot be undone)" => {
            "Сбросить изменения файла в рабочем дереве (нельзя отменить)"
        }
        "Pull mode" => "Режим pull",
        "Delete this comment" => "Удалить этот комментарий",
        "Loading reactions..." => "Загрузка реакций...",
        "Could not load reactions: {}" => "Не удалось загрузить реакции: {}",
        "React" => "Реакция",
        "Load and add reactions for this comment" => {
            "Загрузить и добавить реакции к этому комментарию"
        }
        "Reviewers" => "Ревьюеры",
        "Could not load reviewers: {}" => "Не удалось загрузить ревьюеров: {}",
        "None" => "Нет",
        "Remove reviewer {}" => "Убрать ревьюера {}",
        "Add reviewer" => "Добавить ревьюера",
        "username" => "имя пользователя",
        "Request" => "Запросить",
        "Mark ready for review" => "Снять статус черновика",
        "Convert to draft" => "В черновик",
        "Toggle the draft state of this pull request" => {
            "Переключить статус черновика у этого pull request"
        }
        "Reviewers updated." => "Ревьюеры обновлены.",
        "Updating reviewers..." => "Обновление ревьюеров...",
        "Failed to update reviewers: {}" => "Не удалось обновить ревьюеров: {}",
        "Demo: reviewers updated locally." => "Demo: ревьюеры обновлены локально.",
        "Deleting comment..." => "Удаление комментария...",
        "Comment deleted." => "Комментарий удалён.",
        "Failed to delete comment: {}" => "Не удалось удалить комментарий: {}",
        "Demo: comment deleted locally." => "Demo: комментарий удалён локально.",
        "Could not update reaction: {}" => "Не удалось обновить реакцию: {}",
        "Updating draft state..." => "Обновление статуса черновика...",
        "Demo: draft state updated locally." => "Demo: статус черновика обновлён локально.",
        "Failed to update pull request: {}" => "Не удалось обновить pull request: {}",
        "j/k select · Enter open · m read · u unread · s snooze · x mute repository" => {
            "j/k выбор · Enter открыть · m прочитано · u непрочитано · s отложить · x отключить репозиторий"
        }
        "Marked as unread (locally)." => "Помечено непрочитанным (локально).",
        "Mark unread" => "Пометить непрочитанным",
        "Side-by-side diffs" => "Диффы в две колонки",
        "Show commit and pull request diffs in two columns" => {
            "Показывать диффы коммитов и pull request в две колонки"
        }
        "Side-by-side diff" => "Две колонки",
        "Unified diff" => "Единый diff",
        "Toggle diff layout" => "Переключить вид диффа",
        "Press ? or Esc to close" => "Нажмите ? или Esc, чтобы закрыть",
        "Lists and notifications" => "Списки и уведомления",
        "Move selection in Issues, Pull requests and Notifications" => {
            "Перемещать выбор в Issues, Pull requests и уведомлениях"
        }
        "Open selected notification or item" => "Открыть выбранное уведомление или элемент",
        "Mark selected notification read / unread" => {
            "Пометить выбранное уведомление прочитанным / непрочитанным"
        }
        "Snooze selected notification 1 hour / 1 day" => {
            "Отложить выбранное уведомление на 1 час / 1 день"
        }
        "Mute or unmute the selected notification repository" => {
            "Отключить или включить репозиторий выбранного уведомления"
        }
        "Show or hide this shortcut cheat sheet" => "Показать или скрыть эту шпаргалку",
        "Vim mode: j/k scroll, h/l horizontal, gg/G top/bottom, Ctrl+D/U half page" => {
            "Vim-режим: j/k прокрутка, h/l по горизонтали, gg/G в начало/конец, Ctrl+D/U полстраницы"
        }
        "{} is bound to {}" => "{} назначено на {}",
        "Mark all notifications read" => "Отметить все уведомления прочитанными",
        "Show keyboard shortcuts" => "Показать горячие клавиши",
        "Use unified diffs" => "Включить единый diff",
        "Use side-by-side diffs" => "Включить диффы в две колонки",
        "Diff layout" => "Вид диффа",
        "Side-by-side diffs enabled." => "Диффы в две колонки включены.",
        "Unified diffs enabled." => "Единый diff включён.",
        "Refresh checks" => "Обновить проверки",
        "Reload checks and jobs for this pull request" => {
            "Перезагрузить проверки и job’ы для этого pull request"
        }
        "Demo: checks refreshed locally." => "Demo: проверки обновлены локально.",
        "Open folder" => "Открыть папку",
        "Open the local repository folder" => "Открыть папку локального репозитория",
        "Could not open folder: {}" => "Не удалось открыть папку: {}",
        "Delete branch" => "Удалить ветку",
        "Delete this local branch (git branch -d)" => "Удалить локальную ветку (git branch -d)",
        "Recent commits" => "Последние коммиты",
        "No commits in this repository yet." => "В этом репозитории пока нет коммитов.",
        "by {}" => "автор: {}",
        "Open in Jigit" => "Открыть в Jigit",
        "Stop tracking current repository" => "Перестать отслеживать текущий репозиторий",
        "Track current repository" => "Отслеживать текущий репозиторий",
        "Unstar current repository" => "Снять звезду с текущего репозитория",
        "Star current repository" => "Поставить звезду текущему репозиторию",
        "Fork current repository" => "Сделать форк текущего репозитория",
        "Repository details are still loading." => "Детали репозитория ещё загружаются.",
        "Checks finished for #{}: {} passed, {} failed." => {
            "Проверки для #{} завершены: {} успешно, {} с ошибкой."
        }
        "Checks passed for #{}: {} passed." => "Проверки для #{} пройдены: {} успешно.",
        "Focus search (Ctrl+F)" => "Фокус на поиск (Ctrl+F)",
        "Refresh all connected accounts (Ctrl+R or F5)" => "Обновить все аккаунты (Ctrl+R или F5)",
        "More actions" => "Другие действия",
        "Track repository" => "Отслеживать репозиторий",
        "Stop tracking repository" => "Перестать отслеживать репозиторий",
        "Watch repository" => "Следить за репозиторием",
        "Stop watching repository" => "Перестать следить за репозиторием",
        "Star repository" => "Поставить звезду",
        "Unstar repository" => "Снять звезду",
        "Open upstream: {}" => "Открыть upstream: {}",
        "Click the red trash icon to confirm repository deletion." => {
            "Нажмите красную иконку корзины, чтобы подтвердить удаление репозитория."
        }
        "Not linked" => "Не привязан",
        "Toggle local working copy panel" => "Показать или скрыть панель локальной копии",
        "{} · {} changed · {} conflict(s)" => "{} · изменено файлов: {} · конфликтов: {}",
        "{} · {} changed file(s)" => "{} · изменено файлов: {}",
        "Add reaction" => "Добавить реакцию",
        "Subscribed — click to unsubscribe" => "Вы подписаны — нажмите, чтобы отписаться",
        "Subscribe to notifications" => "Подписаться на уведомления",
        "Labels" => "Метки",
        "Close labels" => "Закрыть метки",
        "Close assignees" => "Закрыть исполнителей",
        "Close milestone" => "Закрыть веху",
        "Cancel edit" => "Отменить редактирование",
        "Appearance" => "Внешний вид",
        "Behaviour" => "Поведение",
        "Shortcuts" => "Горячие клавиши",
        "Filters" => "Фильтры",
        "Search all connected forges" => "Искать по всем подключённым forge",
        "Recent searches" => "Недавние запросы",
        "Expand sidebar" => "Развернуть панель",
        "Collapse sidebar" => "Свернуть панель",
        "Could not load file commits: {}" => "Не удалось загрузить коммиты файлов: {}",
        "Fork of" => "Форк от",
        "Open upstream on forge" => "Открыть upstream на forge",
        "Actions" => "Действия",
        "Add account" => "Добавить аккаунт",
        "Author" => "Автор",
        "Change issue state" => "Изменить состояние issue",
        "Check token and refresh scopes" => "Проверить токен и обновить scopes",
        "Checking token..." => "Проверка токена...",
        "Commit & push" => "Commit и push",
        "Confirm discard all" => "Подтвердить сброс всего",
        "Connect another forge account" => "Подключить ещё один аккаунт forge",
        "Copy reference" => "Скопировать ссылку",
        "Discard all changes" => "Сбросить все изменения",
        "Edit assignees" => "Изменить исполнителей",
        "Edit labels" => "Изменить метки",
        "Edit milestone" => "Изменить веху",
        "Edit title and description" => "Изменить заголовок и описание",
        "Manage accounts" => "Управление аккаунтами",
        "No milestone" => "Без вехи",
        "Participants" => "Участники",
        "Reference" => "Ссылка",
        "Refresh account" => "Обновить аккаунт",
        "Remove account" => "Удалить аккаунт",
        "Show local commit diff" => "Показать локальный diff коммита",
        "Stage all changes, commit and push to the selected remote" => {
            "Добавить все изменения, закоммитить и отправить в выбранный remote"
        }
        "Toggle notifications for this issue" => "Переключить уведомления по этому issue",
        "by" => "от",
        "Copied {}" => "Скопировано {}",
        "Local commit {}" => "Локальный коммит {}",
        "Token check failed: {}" => "Проверка токена не удалась: {}",
        "Token is valid for @{}" => "Токен действителен для @{}",
        "commented {}" => "прокомментировал {}",
        "opened {}" => "открыт {}",
        "· {} comments" => "· комментариев: {}",
        "Issue" => "Issue",
        "Pull request" => "Pull request",
        "Files changed" => "Изменённые файлы",
        "Gitignore template" => "Шаблон .gitignore",
        "Initialize with README" => "Инициализировать с README",
        "License template" => "Шаблон лицензии",
        "No releases published yet." => "Релизов пока нет.",
        "Overview" => "Обзор",
        "Owner" => "Владелец",
        "Personal (@{})" => "Личный (@{})",
        "Demo: repository settings updated locally." => {
            "Демо: настройки репозитория обновлены локально."
        }
        "Saving repository settings..." => "Сохранение настроек репозитория...",
        "Repository settings saved." => "Настройки репозитория сохранены.",
        "Updating comment..." => "Обновление комментария...",
        "Repository settings" => "Настройки репозитория",
        "archived" => "архивный",
        "Homepage" => "Домашняя страница",
        "Open homepage" => "Открыть домашнюю страницу",
        "Topics" => "Темы",
        "Default branch" => "Ветка по умолчанию",
        "Archived" => "Архивный",
        "Save settings" => "Сохранить настройки",
        "Preview" => "Предпросмотр",
        "Write" => "Редактирование",
        "Nothing to preview yet." => "Пока нечего показать.",
        "Failed to save repository settings: {}" => {
            "Не удалось сохранить настройки репозитория: {}"
        }
        "Failed to update comment: {}" => "Не удалось обновить комментарий: {}",
        "Loading diff..." => "Загрузка diff...",
        "Merge the selected branch into the current branch" => "Слить выбранную ветку с текущей",
        "Rebase the current branch onto the selected branch" => {
            "Перебазировать текущую ветку на выбранную"
        }
        "Abort merge" => "Прервать merge",
        "Abort the in-progress merge" => "Прервать текущий merge",
        "Abort rebase" => "Прервать rebase",
        "Abort the in-progress rebase" => "Прервать текущий rebase",
        "Continue rebase" => "Продолжить rebase",
        "Continue the in-progress rebase after staging resolved files" => {
            "Продолжить текущий rebase после добавления разрешённых файлов"
        }
        "Stage hunk" => "Добавить hunk",
        "Stage only this hunk of the file" => "Добавить в индекс только этот hunk файла",
        "@mention" => "@упоминание",
        "Accent color" => "Акцентный цвет",
        "override the theme accent across buttons, links and highlights" => {
            "заменить акцент темы для кнопок, ссылок и выделений"
        }
        "Text size" => "Размер текста",
        "Scale interface text independently of overall zoom" => {
            "Масштабировать текст интерфейса независимо от общего масштаба"
        }
        "Density" => "Плотность",
        "Sidebar background" => "Фон боковой панели",
        "Reset to theme" => "Сбросить к теме",
        "Use the sidebar color from the active theme" => {
            "Использовать цвет боковой панели из активной темы"
        }
        "Pick a custom sidebar background color" => "Выбрать свой цвет фона боковой панели",
        "Theme default" => "Как в теме",
        "Teal" => "Бирюзовый",
        "Blue" => "Синий",
        "Violet" => "Фиолетовый",
        "Rose" => "Розовый",
        "Amber" => "Янтарный",
        "Green" => "Зелёный",
        "Compact" => "Компактная",
        "Comfortable" => "Комфортная",
        "Spacious" => "Просторная",
        "New name" => "Новое имя",
        "Transfer to owner" => "Передать владельцу",
        "current: {}" => "текущий: {}",
        "Leave blank to keep the current owner; enter an organization or group to transfer" => {
            "Оставьте пустым, чтобы сохранить владельца; укажите организацию или группу для передачи"
        }
        "Continue merge" => "Продолжить merge",
        "Continue the in-progress merge after staging resolved files" => {
            "Продолжить текущий merge после добавления разрешённых файлов"
        }
        "Open conflict" => "Открыть конфликт",
        "Open the first conflicted file in the default editor" => {
            "Открыть первый конфликтный файл в редакторе по умолчанию"
        }
        "Open file in the default editor" => "Открыть файл в редакторе по умолчанию",
        "Downloading update..." => "Загрузка обновления...",
        "Updates" => "Обновления",
        "check GitHub Releases for a new Linux AppImage" => {
            "проверка новых Linux AppImage в релизах GitHub"
        }
        "Check for updates" => "Проверить обновления",
        "Query GitHub Releases for the latest Jigit AppImage" => {
            "Запросить в GitHub Releases последний AppImage Jigit"
        }
        "Check automatically on startup" => "Проверять автоматически при запуске",
        "Checking..." => "Проверка...",
        "Downloading and verifying AppImage..." => "Загрузка и проверка AppImage...",
        "Install update" => "Установить обновление",
        "Download the new AppImage, verify its SHA-256 and replace this file" => {
            "Скачать новый AppImage, проверить SHA-256 и заменить этот файл"
        }
        "Automatic replacement is available when running the AppImage." => {
            "Автоматическая замена доступна при запуске из AppImage."
        }
        "Open release page" => "Открыть страницу релиза",
        "Release notes" => "Заметки к релизу",
        "Restart Jigit" => "Перезапустить Jigit",
        "Pick a personal account or organization/group to transfer the repository to" => {
            "Выберите личный аккаунт или организацию/группу для передачи репозитория"
        }
        "Keep current (@{})" => "Оставить текущего (@{})",
        "{} (personal)" => "{} (личный)",
        "Could not load owners: {}" => "Не удалось загрузить владельцев: {}",
        "{} · {} in progress" => "{} · выполняется {}",
        "{} in progress" => "выполняется {}",
        "Could not open file: {}" => "Не удалось открыть файл: {}",
        "Update {} is available (current {})." => "Доступно обновление {} (текущая версия {}).",
        "Current version: {}" => "Текущая версия: {}",
        "Version {} is available (current {})." => "Доступна версия {} (текущая {}).",
        "Asset: {}" => "Файл: {}",
        "Could not open page: {}" => "Не удалось открыть страницу: {}",
        "Jigit is up to date (v{})." => "У Jigit последняя версия (v{}).",
        "Update check failed: {}" => "Проверка обновлений не удалась: {}",
        "Update {} installed; restart Jigit." => "Обновление {} установлено; перезапустите Jigit.",
        "Update {} installed. Restart Jigit to use it." => {
            "Обновление {} установлено. Перезапустите Jigit, чтобы использовать его."
        }
        "Update installation failed: {}" => "Установка обновления не удалась: {}",
        "Could not restart Jigit: {}" => "Не удалось перезапустить Jigit: {}",
        "Automatic replacement is available for the Linux AppImage; download this platform package from the release page." => {
            "Автоматическая замена доступна для Linux AppImage; скачайте пакет для вашей платформы со страницы релиза."
        }
        "Tags" => "Теги",
        "Loading tags..." => "Загрузка тегов...",
        "No tags in this repository." => "В этом репозитории нет тегов.",
        "Open tag" => "Открыть тег",
        "Download tag source as ZIP" => "Скачать исходник тега в ZIP",
        "Download tag source as TAR.GZ" => "Скачать исходник тега в TAR.GZ",
        "{} tag(s)" => "Тегов: {}",
        "Could not load tags: {}" => "Не удалось загрузить теги: {}",
        "Open tag page inside Jigit" => "Открыть страницу тега в Jigit",
        "Open tag on forge" => "Открыть тег на forge",
        "Unknown commit" => "Неизвестный коммит",
        "View commit details" => "Просмотреть детали коммита",
        "Browse files at tag" => "Открыть файлы на этом теге",
        "Open the repository code browser at this tag" => {
            "Открыть браузер кода репозитория на этом теге"
        }
        "Download ZIP" => "Скачать ZIP",
        "Download TAR.GZ" => "Скачать TAR.GZ",
        "All checks passed" => "Все проверки пройдены",
        "Some checks failed" => "Некоторые проверки не пройдены",
        "Checks are running" => "Проверки выполняются",
        "No checks reported" => "Проверки не найдены",
        "Click to view checks" => "Нажмите, чтобы посмотреть проверки",
        "No checks reported for this commit." => "Для этого коммита проверок нет.",
        "Could not load checks: {}" => "Не удалось загрузить проверки: {}",
        "Qualifiers: is:pr, is:issue, author:name, repo:owner/name (or just owner/name)" => {
            "Фильтры: is:pr, is:issue, author:имя, repo:владелец/репо (или просто владелец/репо)"
        }
        "Showing issues and pull requests in {}. Add keywords to search inside." => {
            "Показаны issues и pull requests из {}. Добавьте слова, чтобы искать внутри."
        }
        "Search repositories, issues, pull requests, code and users (Ctrl+F or /)" => {
            "Поиск репозиториев, issues, pull requests, кода и пользователей (Ctrl+F или /)"
        }
        "Search repositories, issues, pull requests, code and users" => {
            "Поиск репозиториев, issues, pull requests, кода и пользователей"
        }
        "Open repositories page" => "Открыть страницу репозиториев",
        "Type a query in the top search field and press Enter to search all connected accounts." => {
            "Введите запрос в верхней строке поиска и нажмите Enter, чтобы искать по всем подключённым аккаунтам."
        }
        "No repositories, issues, pull requests, code or users matched." => {
            "Ничего не найдено среди репозиториев, issues, pull requests, кода и пользователей."
        }
        "Vim mode: j/k scroll, h/l horizontal, gg/G top/bottom, Ctrl+D/U half page, Ctrl+B page, / or Ctrl+F search" => {
            "Vim mode: j/k — прокрутка, h/l — по горизонтали, gg/G — начало/конец, Ctrl+D/U — полстраницы, Ctrl+B — страница, / или Ctrl+F — поиск"
        }
        "Results for \"{}\"" => "Результаты по запросу \"{}\"",
        "Instances" => "Инстансы",
        "All instances" => "Все инстансы",
        "Filter search results by this instance" => {
            "Фильтровать результаты поиска по этому инстансу"
        }
        "No results for the selected instances." => "Нет результатов для выбранных инстансов.",
        "Create a new issue in this repository" => "Создать новый issue в этом репозитории",
        "Create a new pull request in this repository" => {
            "Создать новый pull request в этом репозитории"
        }
        "Heading" => "Заголовок",
        "Bold" => "Жирный",
        "Italic" => "Курсив",
        "Inline code" => "Встроенный код",
        "Link" => "Ссылка",
        "Quote" => "Цитата",
        "Bulleted list" => "Маркированный список",
        "Numbered list" => "Нумерованный список",
        "Task list" => "Список задач",
        "Markdown is supported in the description." => "В описании поддерживается Markdown.",
        "Create issue" => "Создать issue",
        "Create pull request" => "Создать pull request",
        "Repository & account" => "Репозиторий и аккаунт",
        "Branches & git" => "Ветки и git",
        "Create as draft" => "Создать как черновик",
        "Push the checked-out local branch before creating" => {
            "Отправить текущую локальную ветку перед созданием"
        }
        "· None" => "· Нет",
        "Local git" => "Локальный git",
        "Advanced" => "Дополнительно",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    static LANGUAGE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn translates_known_strings_and_falls_back_to_english() {
        let _guard = LANGUAGE_LOCK.lock().unwrap();
        set_language(Language::English);
        assert_eq!(tr("Settings"), "Settings");
        assert_eq!(tr("Untranslated string"), "Untranslated string");

        set_language(Language::Russian);
        assert_eq!(tr("Settings"), "Настройки");
        assert_eq!(tr("Untranslated string"), "Untranslated string");

        set_language(Language::English);
        assert_eq!(tr("Settings"), "Settings");
    }

    #[test]
    fn translates_format_templates_with_arguments() {
        let _guard = LANGUAGE_LOCK.lock().unwrap();
        set_language(Language::English);
        let error = "boom";
        assert_eq!(
            crate::tr_fmt!("Could not load profile: {}", error),
            "Could not load profile: boom"
        );
        set_language(Language::Russian);
        assert_eq!(
            crate::tr_fmt!("Could not load profile: {}", error),
            "Не удалось загрузить профиль: boom"
        );
        assert_eq!(
            crate::tr_fmt!("{} is now {}.", "Ctrl+K", "Command"),
            "Ctrl+K теперь Command."
        );
        set_language(Language::English);
    }
}
