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
        "Wheel scroll speed" => "Скорость прокрутки колесом",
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
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_known_strings_and_falls_back_to_english() {
        set_language(Language::English);
        assert_eq!(tr("Settings"), "Settings");
        assert_eq!(tr("Untranslated string"), "Untranslated string");

        set_language(Language::Russian);
        assert_eq!(tr("Settings"), "Настройки");
        assert_eq!(tr("Untranslated string"), "Untranslated string");

        set_language(Language::English);
        assert_eq!(tr("Settings"), "Settings");
    }
}
