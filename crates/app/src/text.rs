//! Every text of the interface, in one place, in English and in Brazilian Portuguese (docs/spec.md, S3).

use readtree_core::{
    Branch, ChangeKind, CommitId, Error, Group, Head, History, Language, MAX_EDITED_BYTES,
    MAX_FILE_BYTES, MAX_HITS, MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS, NotText, Progress, RelPath,
    Status, Versions,
};
use std::sync::atomic::{AtomicBool, Ordering};

static PORTUGUESE: AtomicBool = AtomicBool::new(false);

/// Everything drawn after this is in the language. Returns its code.
pub fn use_language(language: Language) -> &'static str {
    let portuguese = match language {
        Language::System => prefers_portuguese(sys_locale::get_locales()),
        Language::English => false,
        Language::Portuguese => true,
    };
    PORTUGUESE.store(portuguese, Ordering::Relaxed);
    pick("en", "pt-BR")
}

/// The first language of the person that the app has decides. Without any, it is English.
fn prefers_portuguese(locales: impl IntoIterator<Item = String>) -> bool {
    let mut languages = locales.into_iter().filter_map(|locale| {
        let language = locale.split(['-', '_']).next()?.to_ascii_lowercase();
        ["en", "pt"].contains(&&*language).then_some(language)
    });
    languages.next().is_some_and(|language| language == "pt")
}

fn pick<T>(english: T, portuguese: T) -> T {
    match PORTUGUESE.load(Ordering::Relaxed) {
        true => portuguese,
        false => english,
    }
}

/// One of the functions below, for a table made before the language is known.
pub type Text = fn() -> &'static str;

/// One function for each text, so that none can miss a language.
/// `tests/boundary.rs` refuses the names of some modules, and one of them is also the plural article of
/// Portuguese. Write the text in another way.
macro_rules! texts {
    ($($(#[$doc:meta])* $name:ident: $english:literal, $portuguese:literal;)*) => {
        $($(#[$doc])* pub fn $name() -> &'static str {
            pick($english, $portuguese)
        })*
    };
}

pub const APP: &str = "Readtree";
pub const ESCAPE: &str = "esc";
pub const ENTER: &str = "↵";
pub const UP_DOWN: &str = "↑ ↓";
pub const MATCH_CASE_LABEL: &str = "Aa";
pub const SMALLER_TEXT_LABEL: &str = "A−";
pub const LARGER_TEXT_LABEL: &str = "A+";
/// Each language has its own name, for who does not read the one on the screen.
pub const ENGLISH: &str = "English";
pub const PORTUGUESE_NAME: &str = "Português (Brasil)";
pub const PREVIEW_CODE: &str = "pub fn table(harbor: &Harbor) -> String {
    let mut text = String::new();
}";

texts! {
    quit: "Quit Readtree", "Encerrar Readtree";
    no_project: "Open a project to read it", "Abra um projeto para ler";
    no_project_hint: "Readtree changes a file only when you allow it and save it.", "O Readtree só altera um arquivo quando você libera a edição e salva.";
    open_project: "Open project", "Abrir projeto";
    project_menu: "Project menu", "Menu do projeto";
    choose: "Choose", "Escolher";
    open: "Open", "Abrir";
    close_project: "Close project", "Fechar projeto";
    move_up: "Move up", "Mover para cima";
    move_down: "Move down", "Mover para baixo";
    recent: "Recent projects", "Projetos recentes";
    find_recent: "Find a recent project", "Buscar um projeto recente";
    no_recent_found: "No recent project found", "Nenhum projeto recente encontrado";
    choose_folder: "Choose a folder…", "Escolher uma pasta…";
    folder_not_found: "Folder not found", "Pasta não encontrada";
    try_again: "Try again", "Tentar de novo";
    remove_project: "Remove from sidebar", "Remover da barra lateral";
    no_file: "No open file", "Nenhum arquivo aberto";
    show_side: "Show side panel", "Mostrar o painel lateral";
    no_file_hint: "Choose a file in the tree.", "Escolha um arquivo na árvore.";
    open_anyway: "Open anyway", "Abrir mesmo assim";
    show_diff: "Show diff", "Mostrar o diff";
    last_content: "This is the last content read.", "Este é o último conteúdo lido.";
    not_watched: "The system does not report every change here. The app updates when you come back to its window.", "O sistema não avisa sobre todas as alterações aqui. O app se atualiza quando você volta para a janela dele.";
    empty_folder: "Empty folder", "Pasta vazia";
    read_only: "Read-only", "Somente leitura";
    editing: "Editing", "Editando";
    unsaved: "Not saved", "Não salvo";
    allow_editing: "Allow editing", "Liberar edição";
    lock_file: "Lock the file", "Travar o arquivo";
    allow_or_lock: "Allow editing, or lock the file", "Liberar edição, ou travar o arquivo";
    save_file: "Save file", "Salvar arquivo";
    save: "Save", "Salvar";
    discard: "Discard", "Descartar";
    cancel: "Cancel", "Cancelar";
    reload: "Reload", "Recarregar";
    save_over: "Save over", "Salvar por cima";
    discard_is_final: "What you discard cannot be recovered.", "Não dá para recuperar o que você descartar.";
    changed_on_disk: "The file changed on the disk. Your text is still here, not saved. Reload discards your text, and Save over discards the version on the disk.", "O arquivo mudou no disco. O seu texto continua aqui, sem salvar. Recarregar descarta o seu texto, e Salvar por cima descarta a versão do disco.";
    text_kept: "Your text is still here, not saved.", "O seu texto continua aqui, sem salvar.";
    go_to_file: "Go to file", "Ir para arquivo";
    /// In the empty field.
    go_to_hint: "Name of a file, :line or @symbol", "Nome do arquivo, :linha ou @símbolo";
    no_symbol_found: "No symbol found in this file", "Nenhum símbolo encontrado neste arquivo";
    no_symbols_here: "Readtree does not know the symbols of what is on the screen", "O Readtree não conhece símbolos do que está na tela";
    finding_symbols: "Finding the symbols of the file…", "Procurando cada símbolo do arquivo…";
    symbol_function: "function", "função";
    symbol_type: "type", "tipo";
    symbol_module: "module", "módulo";
    symbol_macro: "macro", "macro";
    symbol_heading: "heading", "título";
    no_file_found: "No file found", "Nenhum arquivo encontrado";
    files: "Files", "Arquivos";
    changes: "Changes", "Alterações";
    search: "Search", "Busca";
    history: "History", "Histórico";
    no_changed_files: "No file changed here.", "Nenhum arquivo alterado aqui.";
    merge: "It joins branches. The files are compared with the first one.", "Une branches. A comparação é com o primeiro deles.";
    branch: "Branch: ", "Branch: ";
    current_branch: "current", "atual";
    compare_with: "Compare with: ", "Comparar com: ";
    no_comparison: "none", "nenhum";
    choose_branch: "Choose a branch, a tag or a commit", "Escolha um branch, uma tag ou um commit";
    find_branch: "Find by name, or by the hash of a commit", "Buscar por nome, ou pelo hash de um commit";
    find_commit: "Find by message, author or hash", "Buscar por mensagem, autor ou hash";
    no_commit_found: "No commit found.", "Nenhum commit encontrado.";
    still_looking: "Still looking in the older commits…", "Ainda buscando no histórico mais antigo…";
    file_history: "History of this file", "Histórico deste arquivo";
    all_commits: "Show all the commits", "Mostrar todo o histórico";
    all_changes: "All the changes", "Todas as alterações";
    all_changes_hint: "Everything that the first one changed since it left the other one.", "Tudo o que o primeiro alterou desde que saiu do outro.";
    not_related: "The two have no commit in common, so everything that is not the same in them is here.", "Os dois não têm nenhum commit em comum, então aqui está tudo o que é diferente entre eles.";
    search_term: "Search the project", "Buscar no projeto";
    search_everywhere: "Search every open project", "Buscar em cada projeto aberto";
    search_files: "Files, such as: src .rs", "Arquivos, como: src .rs";
    search_files_label: "Only in files with these words in the path", "Só em arquivos com estas palavras no caminho";
    use_regex: "Use a regular expression", "Usar uma expressão regular";
    match_case: "Match case", "Diferenciar maiúsculas de minúsculas";
    toggle_side: "Show or hide side panel", "Mostrar ou esconder o painel lateral";
    divider: "Width of the side panel", "Largura do painel lateral";
    smaller_text: "Decrease text size", "Diminuir o texto";
    larger_text: "Increase text size", "Aumentar o texto";
    use_light: "Use light theme", "Usar o tema claro";
    use_dark: "Use dark theme", "Usar o tema escuro";
    use_system: "Use system theme", "Usar o tema do sistema";
    not_saved: "The settings and the open projects could not be saved.", "Não foi possível salvar as configurações e a lista de projetos abertos.";
    settings: "Settings", "Configurações";
    text_size_hint: "Code and documents", "Código e documentos";
    restore_defaults: "Restore defaults", "Restaurar padrões";
    general: "General", "Geral";
    language: "Language", "Idioma";
    when_opened: "When the app opens", "Quando o app abre";
    when_opened_hint: "Starting empty, the projects of the last time are in the recent ones, without their tabs.", "Começando vazio, cada projeto da última vez fica nos recentes, sem as abas.";
    resume: "Resume where I left off", "Continuar de onde parei";
    start_empty: "Start empty", "Começar vazio";
    version: "Version", "Versão";
    version_hint: "Readtree does not check for updates.", "O Readtree não procura atualizações.";
    appearance: "Appearance", "Aparência";
    system: "System", "Sistema";
    light: "Light", "Claro";
    dark: "Dark", "Escuro";
    code_font: "Code font", "Fonte do código";
    document_font: "Document font", "Fonte dos documentos";
    text_size: "Text size", "Tamanho do texto";
    line_height: "Line height", "Altura da linha";
    line_height_hint: "Space between the lines", "Espaço entre as linhas";
    any_font: "Any font installed on this computer", "Qualquer fonte instalada neste computador";
    document_font_hint: "Used in the reading view", "Usada na leitura de documentos";
    compact: "Compact", "Compacta";
    normal: "Normal", "Normal";
    relaxed: "Relaxed", "Espaçada";
    ligatures: "Ligatures", "Ligaduras";
    ligatures_hint: "Join signs such as -> and !=", "Unem sinais como -> e !=";
    system_font: "System font", "Fonte do sistema";
    preview_document: "Tide tables for small harbors.", "Tabelas de maré para portos pequenos.";
    reading: "Reading", "Leitura";
    wrap_lines: "Wrap long lines", "Quebrar linhas longas";
    wrap_lines_hint: "Avoids scrolling sideways.", "Evita rolar para o lado.";
    not_wrapped: "Wrapping is off in this file. It has a very long line, which also shows without colors.", "A quebra de linhas está desligada neste arquivo. Ele tem uma linha muito longa, que também aparece sem cores.";
    conflict: "In conflict. The marked lines separate the versions. To resolve it, allow the editing of the file, or use another program.", "Em conflito. As linhas marcadas separam as versões. Para resolver, libere a edição do arquivo ou use outro programa.";
    /// Such as when one side deleted the file, or after someone resolved it without telling Git.
    conflict_without_lines: "In conflict, but nothing in the file separates the versions. Resolve it in another program.", "Em conflito, mas nada no arquivo separa as versões. Resolva em outro programa.";
    diff_in_conflict_hint: "Git keeps more than one version of it now. View the file to see them.", "O Git guarda mais de uma versão dele agora. Veja o arquivo para encontrar as versões.";
    unified: "Unified", "Unificado";
    side_by_side: "Side by side", "Lado a lado";
    ignore_spaces: "Ignore spaces", "Ignorar espaços";
    ignore_spaces_hint: "Hide the changes that are only in spaces", "Esconder mudanças só de espaços";
    view_file: "View file", "Ver arquivo";
    view_version: "View version", "Ver versão";
    view_changes: "View changes", "Ver alterações";
    /// The name of the command of Git that does the same.
    blame: "Blame", "Autoria";
    view_commit: "View commit", "Ver commit";
    blame_before: "Blame before", "Autoria anterior";
    blame_before_hint: "Open the file as it was before this commit, with its blame", "Abrir o arquivo como era antes deste commit, com a autoria";
    ignored_unread: "Could not read the commits to ignore", "Não foi possível ler a lista de commits a ignorar";
    ignored_unread_hint: "A file that blame.ignoreRevsFile names, or .git-blame-ignore-revs, is missing, is outside the repository, is over 1 MB or has a line that is not a full hash", "Um arquivo indicado em blame.ignoreRevsFile, ou o .git-blame-ignore-revs, não existe, está fora do repositório, passa de 1 MB ou tem uma linha que não é um hash completo";
    not_committed: "Not committed yet", "Ainda sem commit";
    finding_commits: "Finding the commit of each line…", "Procurando o commit de cada linha…";
    no_lines: "The file is empty.", "O arquivo está vazio.";
    /// A symbolic link, a file that Git LFS keeps, or one that has just changed.
    no_line_commits: "Git does not keep these lines in the history of this file.", "O Git não guarda estas linhas no histórico deste arquivo.";
    no_changed_lines: "No changed lines", "Nenhuma linha alterada";
    no_changed_lines_hint: "Both versions have the same text.", "As duas versões têm o mesmo texto.";
    only_spaces: "Only spaces changed", "Só espaços mudaram";
    only_spaces_hint: "Ignore spaces is on, so these lines do not show.", "Ignorar espaços está ligado, então estas linhas não aparecem.";
    show_spaces: "Show these lines", "Mostrar estas linhas";
    line_numbers: "Line numbers", "Números de linha";
    source: "Source", "Código";
    image: "Image", "Imagem";
    /// The size is `MAX_BYTES` in `document.rs`.
    only_source: "This document has more than 1 MB or is too complex, so only its source shows.", "Este documento tem mais de 1 MB ou é complexo demais, então só o código dele aparece.";
    tab_width: "Tab width", "Largura da tabulação";
    tab_width_hint: "In spaces.", "Em espaços.";
    open_markdown: "Open Markdown in", "Abrir Markdown em";
    open_markdown_hint: "A tab where you chose Reading or Source stays with that choice.", "Uma aba onde você escolheu Leitura ou Código fica com essa escolha.";
    diff: "Diff", "Diff";
    diff_format: "Format", "Formato";
    diff_format_hint: "A tab where you chose the format stays with that choice.", "Uma aba onde você escolheu o formato fica com essa escolha.";
    diff_lines: "Lines around each change", "Linhas ao redor de cada alteração";
    /// The numbers are `MAX_WHOLE_BYTES` and `CONTEXT` in `diff.rs` of the core.
    diff_lines_hint: "At most 10 when the two versions of the file have more than 5 MB together.", "No máximo 10 quando as duas versões do arquivo têm juntas mais de 5 MB.";
    whole_file: "Whole file", "Arquivo inteiro";
    shortcuts: "Shortcuts", "Atalhos";
    find_in_file: "Find in file", "Buscar no arquivo";
    /// The number is `CONTEXT` in `diff.rs` of the core.
    find_in_part: "This file is large, so only the 10 lines around each change are here.", "Este arquivo é grande, então só as 10 linhas ao redor de cada alteração estão aqui.";
    whole_word: "Whole word", "Palavra inteira";
    previous_match: "Previous match", "Resultado anterior";
    next_match: "Next match", "Próximo resultado";
    close_find: "Close the search", "Fechar a busca";
    search_project: "Search in project", "Buscar no projeto";
    go_to_project: "Go to project", "Ir para projeto";
    /// Between the first shortcut and the last one.
    to: "to", "a";
    next_tab: "Next tab", "Próxima aba";
    previous_tab: "Previous tab", "Aba anterior";
    go_back: "Go back", "Voltar";
    go_forward: "Go forward", "Avançar";
    next_change: "Next change in the diff", "Próxima alteração no diff";
    previous_change: "Previous change in the diff", "Alteração anterior no diff";
    copy_path: "Copy the path of the file", "Copiar o caminho do arquivo";
    copy_hash: "Copy the whole hash", "Copiar o hash inteiro";
    copy_path_with_line: "Copy the path with the line", "Copiar o caminho com a linha";
    path_not_copied: "The path was not copied. It has a line break or another control character.", "O caminho não foi copiado. Ele tem uma quebra de linha ou outro caractere de controle.";
    close_tab: "Close tab", "Fechar aba";
    load_images: "Load images", "Carregar imagens";
    link: "link", "link";
    link_outside: "link outside the project", "link para fora do projeto";
    link_broken: "broken link", "link quebrado";
}

pub fn diff_in_conflict(name: &str) -> String {
    pick(
        format!("{name} is in conflict"),
        format!("{name} está em conflito"),
    )
}

/// `None` is the project itself.
pub fn cannot_open(name: Option<&str>) -> String {
    match name {
        Some(name) => pick(
            format!("Could not open {name}"),
            format!("Não foi possível abrir {name}"),
        ),
        None => pick(
            "Could not open the project",
            "Não foi possível abrir o projeto",
        )
        .into(),
    }
}

/// Of the repository of the project, in the top bar.
pub fn head(head: &Result<Head, Error>) -> String {
    match head {
        Ok(Head::Branch(name)) => name.clone(),
        Ok(Head::NoCommits(name)) => pick(
            format!("{name}, no commits yet"),
            format!("{name}, ainda sem commits"),
        ),
        Ok(Head::Detached(hash)) => pick(format!("Detached at {hash}"), format!("Solto em {hash}")),
        Err(_) => pick(
            "The Git branch could not be read",
            "Não foi possível ler o branch do Git",
        )
        .into(),
    }
}

/// What the Changes panel says besides the list.
pub fn changes_notice(read: &Result<Option<Status>, Error>) -> Option<&'static str> {
    match read {
        Ok(None) => Some(pick(
            "This folder is not a Git repository. You can still read its files as usual.",
            "Esta pasta não é um repositório Git. Você ainda pode ler cada arquivo normalmente.",
        )),
        Ok(Some(status)) => match (status.is_part, status.changes.is_empty()) {
            (false, false) => None,
            (false, true) => Some(pick(
                "No changes since the last commit.",
                "Nenhuma alteração desde o último commit.",
            )),
            (true, false) => Some(pick(
                "This folder is part of a larger repository. Only the changes in it show.",
                "Esta pasta faz parte de um repositório maior. Só as alterações dela aparecem.",
            )),
            (true, true) => Some(pick(
                "No changes in this folder, which is part of a larger repository.",
                "Nenhuma alteração nesta pasta, que faz parte de um repositório maior.",
            )),
        },
        Err(Error::UnsupportedRepository) => Some(pick(
            "The format of this Git repository is not supported yet. You can still read its files as usual.",
            "O formato deste repositório Git ainda não é aceito. Você ainda pode ler cada arquivo normalmente.",
        )),
        Err(Error::MissingObject) => Some(pick(
            "Part of the Git data is not on this computer, and Readtree never downloads it. You can still read the files as usual.",
            "Parte dos dados do Git não está neste computador, e o Readtree nunca baixa esses dados. Você ainda pode ler cada arquivo normalmente.",
        )),
        Err(_) => Some(pick(
            "The Git repository could not be read. You can still read its files as usual.",
            "Não foi possível ler o repositório Git. Você ainda pode ler cada arquivo normalmente.",
        )),
    }
}

/// A branch may have the same name.
pub fn tag(tag: &Branch) -> String {
    format!("{tag} (tag)")
}

/// What the History panel says above the commits. They may be none.
pub fn history_notice(
    start: &Result<Option<History>, Error>,
    is_empty: bool,
) -> Option<&'static str> {
    match start {
        Ok(None) => changes_notice(&Ok(None)),
        Err(Error::NotFound) => Some(pick(
            "This branch or tag does not exist anymore. Choose another one.",
            "Este branch ou esta tag não existe mais. Escolha outro.",
        )),
        Err(Error::NotACommit) => Some(pick(
            "This tag does not lead to a commit, so it has no history.",
            "Esta tag não leva a um commit, então não tem histórico.",
        )),
        Err(e) => changes_notice(&Err(e.clone())),
        Ok(Some(history)) if history.is_of_file() => is_empty.then(|| {
            pick(
                "No commit has this file.",
                "Nenhum commit tem este arquivo.",
            )
        }),
        Ok(Some(history)) if history.is_comparison() => match (is_empty, history.is_part) {
            (true, false) => Some(pick(
                "The first one has no commit that the other one does not have.",
                "O primeiro não tem nenhum commit que o outro não tenha.",
            )),
            (true, true) => Some(pick(
                "No commit that only the first one has changed this folder, which is part of a larger repository.",
                "Nenhum commit que só o primeiro tem alterou esta pasta, que faz parte de um repositório maior.",
            )),
            (false, true) => history_part(),
            (false, false) => None,
        },
        Ok(Some(history)) => match (is_empty, history.is_part) {
            (true, false) => Some(pick("No commits yet.", "Ainda sem commits.")),
            (true, true) => Some(pick(
                "No commit changed this folder, which is part of a larger repository.",
                "Nenhum commit alterou esta pasta, que faz parte de um repositório maior.",
            )),
            (false, true) => history_part(),
            (false, false) => None,
        },
    }
}

fn history_part() -> Option<&'static str> {
    Some(pick(
        "This folder is part of a larger repository. Only the commits that changed it show.",
        "Esta pasta faz parte de um repositório maior. Só aparecem commits que alteraram algo nela.",
    ))
}

/// Below the commits that could be read.
pub fn older_commits(e: &Error) -> &'static str {
    match e {
        Error::MissingObject => pick(
            "The older commits are not on this computer, and Readtree never downloads them.",
            "Cada commit mais antigo que estes não está neste computador, e o Readtree nunca baixa nenhum.",
        ),
        _ => pick(
            "The older commits could not be read.",
            "Não foi possível ler nenhum commit mais antigo.",
        ),
    }
}

/// In place of the files of a commit.
pub fn commit_error(e: &Error) -> &'static str {
    match e {
        Error::MissingObject => pick(
            "Its files are not on this computer, and Readtree never downloads them.",
            "O conteúdo dele não está neste computador, e o Readtree nunca o baixa.",
        ),
        _ => pick(
            "Its files could not be read.",
            "Não foi possível ler o conteúdo dele.",
        ),
    }
}

pub fn group(group: Group) -> &'static str {
    match group {
        Group::Conflict => pick("In conflict", "Em conflito"),
        Group::Unstaged => pick("Unstaged", "Fora do stage"),
        Group::Staged => pick("Staged", "No stage"),
    }
}

/// The letter that Git uses, and what it means.
pub fn change(kind: ChangeKind) -> (&'static str, &'static str) {
    match kind {
        ChangeKind::Modified => ("M", pick("Modified", "Modificado")),
        ChangeKind::Added => ("A", pick("Added", "Adicionado")),
        ChangeKind::Deleted => ("D", pick("Deleted", "Apagado")),
        ChangeKind::Renamed => ("R", pick("Renamed", "Renomeado")),
        ChangeKind::Type => ("T", pick("Type changed", "Tipo alterado")),
        ChangeKind::Untracked => ("U", pick("Untracked", "Não rastreado")),
        ChangeKind::Conflict => ("C", pick("In conflict", "Em conflito")),
        ChangeKind::NotCompared => {
            let text = pick("Could not compare", "Não comparado");
            (text, text)
        }
    }
}

/// A file that changed, in words.
pub fn changed_file(kind: ChangeKind, path: &RelPath, from: Option<&RelPath>) -> String {
    match from {
        Some(from) => format!("{path}, {}", renamed(from)),
        None => format!("{path}, {}", change(kind).1),
    }
}

pub fn renamed(from: &RelPath) -> String {
    pick(
        format!("Renamed from {from}"),
        format!("Renomeado de {from}"),
    )
}

/// The folder of a file, and where it was before.
pub fn after(folder: &str, from: &RelPath) -> String {
    format!("{folder} ← {from}").trim_start().into()
}

/// The name of a project in the sidebar when its folder did not open.
pub fn unavailable(name: &str) -> String {
    pick(
        format!("{name}, unavailable"),
        format!("{name}, indisponível"),
    )
}

/// The name of a project in the sidebar when it has changes.
pub fn with_changes(name: &str, count: usize) -> String {
    match count {
        1 => pick(
            format!("{name}, 1 changed file"),
            format!("{name}, 1 arquivo alterado"),
        ),
        _ => pick(
            format!("{name}, {count} changed files"),
            format!("{name}, {count} arquivos alterados"),
        ),
    }
}

/// `again` when it is not there for the second time.
pub fn folder_was_at(name: &str, folder: &str, again: bool) -> String {
    let start = match again {
        true => pick(
            format!("The folder is still not at {folder}."),
            format!("A pasta ainda não está em {folder}."),
        ),
        false => pick(
            format!("The {name} project was at {folder}."),
            format!("O projeto {name} estava em {folder}."),
        ),
    };
    let end = pick(
        "If it is on an external drive, connect it and try again.",
        "Se ela fica em um disco externo, conecte o disco e tente de novo.",
    );
    format!("{start} {end}")
}

pub fn pixels(size: u8) -> String {
    format!("{size} px")
}

/// What the app does with the name of a font that the person typed. `None` when there is no name.
pub fn typed_font(name: &str, found: bool) -> Option<String> {
    match (name, found) {
        ("", _) => None,
        (_, true) => Some(pick(format!("Using {name}."), format!("Usando {name}."))),
        (_, false) => Some(pick(
            format!("{name} was not found on this computer. Using the font of the system."),
            format!("{name} não foi encontrada neste computador. Usando a fonte do sistema."),
        )),
    }
}

/// Of a link, which comes from the document and may be of any size.
pub fn address(address: &str) -> String {
    const MAX: usize = 300;
    match address.char_indices().nth(MAX) {
        Some((end, _)) => format!("{}…", &address[..end]),
        None => address.into(),
    }
}

pub fn not_opened(link: &str) -> String {
    format!(
        "{}: {}",
        pick("This link does not open", "Este link não abre"),
        address(link)
    )
}

pub fn copied(path: &str) -> String {
    format!("{}: {path}", pick("Copied", "Copiado"))
}

/// The sites are the ones found so far, so the text does not say that they are all.
pub fn blocked_images(sites: &[impl AsRef<str>]) -> String {
    let some: Vec<_> = sites.iter().take(3).map(|s| address(s.as_ref())).collect();
    let some = some.join(", ");
    pick(
        format!(
            "This document has images from other sites, such as {some}. Whoever hosts them will see your IP address."
        ),
        format!(
            "Este documento tem imagens de outros sites, como {some}. Quem hospeda essas imagens verá o seu endereço IP."
        ),
    )
}

pub fn cannot_edit(e: &Error) -> String {
    let start = pick(
        "This file cannot be edited.",
        "Este arquivo não pode ser editado.",
    );
    format!("{start} {}", error(e))
}

pub fn not_saved_file(e: &Error) -> String {
    let start = pick(
        "The file was not saved.",
        "Não foi possível salvar o arquivo.",
    );
    format!("{start} {} {}", error(e), text_kept())
}

/// In the footer, until the person saves or discards the text of the drafts.
pub fn recovered(names: &[String]) -> String {
    match names {
        [name] => pick(
            format!("Recovered the text of {name}, not saved yet"),
            format!("Texto de {name} recuperado, ainda não salvo"),
        ),
        _ => pick(
            format!("Recovered the text of {} files, not saved yet", names.len()),
            format!(
                "Texto de {} arquivos recuperado, ainda não salvo",
                names.len()
            ),
        ),
    }
}

/// Before the files with text that was not saved leave the screen.
pub fn save_first(names: &[String]) -> String {
    match names {
        [name] => pick(
            format!("Save the changes in {name}?"),
            format!("Salvar as alterações em {name}?"),
        ),
        _ => pick(
            format!("Save the changes in {} files?", names.len()),
            format!("Salvar as alterações em {} arquivos?", names.len()),
        ),
    }
}

pub fn close_file(name: &str) -> String {
    pick(format!("Close {name}"), format!("Fechar {name}"))
}

pub fn temporary_tab(path: &str) -> String {
    pick(
        format!("{path}\nDouble-click to keep this tab"),
        format!("{path}\nClique duas vezes para manter esta aba"),
    )
}

/// Tells apart two open files with the same name.
pub fn file_in(name: &str, folder: &str) -> String {
    format!("{name} ({folder})")
}

/// The name of a tab with the changes of a file.
pub fn changes_of(name: &str, versions: Versions) -> String {
    match versions {
        Versions::Commit(id) => format!("{name} ({id})"),
        Versions::Between(from, to) => format!("{name} ({from}..{to})"),
        Versions::Local(Group::Staged) => {
            pick(format!("{name} (staged)"), format!("{name} (no stage)"))
        }
        _ => pick(format!("{name} (changes)"), format!("{name} (alterações)")),
    }
}

/// The name of a tab with the file as it was in a commit.
pub fn copy_hash_of(id: CommitId) -> String {
    pick(format!("Copy the hash {id}"), format!("Copiar o hash {id}"))
}

pub fn at_commit(name: &str, id: CommitId) -> String {
    pick(format!("{name} at {id}"), format!("{name} em {id}"))
}

pub fn view_version_hint(id: CommitId) -> String {
    pick(
        format!("View the file as it was in {id}"),
        format!("Ver o arquivo como era em {id}"),
    )
}

pub fn changed_lines(added: usize, removed: usize) -> String {
    let one = added == 1;
    let (added, removed_text) = (thousands(added as u64), thousands(removed as u64));
    let lines = match one {
        true => pick("line added", "linha adicionada"),
        false => pick("lines added", "linhas adicionadas"),
    };
    let end = match removed {
        1 => pick("removed", "removida"),
        _ => pick("removed", "removidas"),
    };
    format!("{added} {lines}, {removed_text} {end}")
}

/// The modes are the ones of Git.
pub fn mode_changed(old: u32, new: u32) -> String {
    let mode = |mode: u32| {
        let name = match mode {
            0o100644 => pick("file", "arquivo"),
            0o100755 => pick("executable file", "arquivo executável"),
            0o120000 => pick("symbolic link", "link simbólico"),
            0o160000 => pick("submodule", "submódulo"),
            _ => return format!("{mode:o}"),
        };
        format!("{mode:o} ({name})")
    };
    let (old, new) = (mode(old), mode(new));
    pick(
        format!("Mode changed from {old} to {new}."),
        format!("Modo alterado de {old} para {new}."),
    )
}

pub fn large_file(name: &str) -> String {
    pick(
        format!("Large file: {name}"),
        format!("Arquivo grande: {name}"),
    )
}

pub fn large_diff(name: &str) -> String {
    pick(
        format!("Large diff: {name}"),
        format!("Diff grande: {name}"),
    )
}

pub fn not_text_title(name: &str) -> String {
    pick(
        format!("Cannot show the changes of {name} as text"),
        format!("Não é possível mostrar as alterações de {name} como texto"),
    )
}

pub fn not_text(n: &NotText) -> String {
    let why = match n.why {
        Error::Binary => pick(
            "It is a binary file, or was one.",
            "É um arquivo binário, ou já foi.",
        ),
        _ => pick(
            "The encoding of a version is not supported. UTF-8 works, and UTF-16 with a byte order mark.",
            "A codificação de uma das versões não é aceita. UTF-8 funciona, e UTF-16 com marca de ordem de bytes.",
        ),
    };
    let sizes = match (n.old_size.map(bytes), n.new_size.map(bytes)) {
        (Some(old), Some(new)) => pick(
            format!("Old size: {old}. New size: {new}."),
            format!("Tamanho antigo: {old}. Tamanho novo: {new}."),
        ),
        (Some(old), None) => pick(
            format!("Old size: {old}. The file was deleted."),
            format!("Tamanho antigo: {old}. O arquivo foi apagado."),
        ),
        (None, Some(new)) => pick(
            format!("The file is new. Size: {new}."),
            format!("O arquivo é novo. Tamanho: {new}."),
        ),
        (None, None) => String::new(),
    };
    format!("{why} {sizes}")
}

/// Exact, because the two sizes may differ by little.
fn bytes(count: u64) -> String {
    match count {
        1 => "1 byte".into(),
        _ => format!("{} bytes", thousands(count)),
    }
}

fn thousands(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        _ => {
            let mark = pick(',', '.');
            format!("{}{mark}{:03}", thousands(n / 1000), n % 1000)
        }
    }
}

pub fn error(e: &Error) -> String {
    let text = match e {
        Error::NotFound => pick("It does not exist.", "Não existe."),
        Error::NoPermission => pick(
            "The system does not allow reading it.",
            "O sistema não permite a leitura.",
        ),
        Error::Outside => pick(
            "It points outside the project, so it is not followed.",
            "Aponta para fora do projeto, então não é seguido.",
        ),
        Error::LinkCycle => pick(
            "Its symbolic links form a cycle.",
            "Há um ciclo de links simbólicos.",
        ),
        Error::NotAFolder => pick("It is not a folder.", "Não é uma pasta."),
        Error::NotAFile => pick("It is not a regular file.", "Não é um arquivo comum."),
        Error::Binary => pick("It is a binary file.", "É um arquivo binário."),
        Error::UnsupportedEncoding => pick(
            "Its encoding is not supported. UTF-8 works, and UTF-16 with a byte order mark.",
            "A codificação não é aceita. UTF-8 funciona, e UTF-16 com marca de ordem de bytes.",
        ),
        Error::Large(bytes) => {
            let size = megabytes(bytes);
            return pick(
                format!("It has {size} MB. It may take a while to open, and a lot of memory."),
                format!("Tem {size} MB. Pode demorar para abrir e usar muita memória."),
            );
        }
        Error::TooLarge(bytes) => {
            let (size, limit) = (megabytes(bytes), megabytes(&MAX_FILE_BYTES));
            return pick(
                format!("It has {size} MB, and the limit is {limit} MB."),
                format!("Tem {size} MB, e o limite é {limit} MB."),
            );
        }
        Error::LargeImage => {
            let (size, pixels) = (megabytes(&MAX_IMAGE_BYTES), MAX_IMAGE_PIXELS / 1_000_000);
            return pick(
                format!("The limit for an image is {size} MB and {pixels} million pixels."),
                format!("O limite para uma imagem é {size} MB e {pixels} milhões de pixels."),
            );
        }
        Error::DamagedImage => pick(
            "The image is damaged, or too complex to show.",
            "A imagem está danificada ou é complexa demais para mostrar.",
        ),
        Error::ManyChanges { added, removed } => {
            let lines = changed_lines(*added as usize, *removed as usize);
            let slow = pick("It may take a while to open.", "Pode demorar para abrir.");
            return format!("{lines}. {slow}");
        }
        Error::MissingObject => pick(
            "Part of the Git data is not on this computer.",
            "Parte dos dados do Git não está neste computador.",
        ),
        Error::NotACommit => pick("It is not a commit.", "Não é um commit."),
        Error::NeedsFilter => pick(
            "Git compares it with the help of another program, and Readtree does not run it.",
            "O Git faz a comparação com a ajuda de outro programa, e o Readtree não executa esse programa.",
        ),
        Error::UnsupportedRepository => pick(
            "The format of its Git repository is not supported.",
            "O formato do repositório Git não é aceito.",
        ),
        // The reason comes in English.
        Error::InvalidPattern(why) => {
            return pick(
                format!("The regular expression does not work: {why}"),
                format!("A expressão regular não funciona: {why}"),
            );
        }
        Error::NeverEdited => pick(
            "Readtree does not edit symbolic links, or what is in .git.",
            "O Readtree não edita links simbólicos, nem o que está em .git.",
        ),
        Error::TooLargeToEdit(bytes) => {
            let (size, limit) = (megabytes(bytes), megabytes(&MAX_EDITED_BYTES));
            return pick(
                format!("It has {size} MB, and the limit to edit is {limit} MB."),
                format!("Tem {size} MB, e o limite para editar é {limit} MB."),
            );
        }
        Error::NotWritable => pick(
            "The system does not allow writing in it.",
            "O sistema não permite a escrita.",
        ),
        Error::Changed => pick(
            "It changed on the disk after it was read.",
            "Mudou no disco depois da leitura.",
        ),
        // The reason comes in the language of the system.
        Error::Incomplete(why) => {
            return pick(
                format!("Saving stopped in the middle, so the file may be incomplete: {why}"),
                format!("A gravação parou no meio, então o arquivo pode estar incompleto: {why}"),
            );
        }
        // In the language of the system.
        Error::Other(message) => message,
    };
    text.into()
}

/// How a search is going, and what it left out. `everywhere` when it is in every open project.
pub fn progress(p: &Progress, everywhere: bool) -> String {
    if let Some(e) = &p.error {
        return error(e);
    }
    let count = |n: usize, one: &str, many: &str| match n {
        1 => format!("1 {one}"),
        _ => format!("{n} {many}"),
    };
    let files = |n| count(n, pick("file", "arquivo"), pick("files", "arquivos"));
    let mut parts = vec![match (p.hits, p.done) {
        (_, true) if p.more => {
            let (hits, most) = (thousands(p.hits as u64), thousands(MAX_HITS as u64));
            let (start, limit) = match everywhere {
                false => (
                    pick(
                        format!("Showing the first {hits} results"),
                        format!("Mostrando só {hits} resultados"),
                    ),
                    String::new(),
                ),
                true => (
                    pick(
                        format!("Showing {hits} results"),
                        format!("Mostrando {hits} resultados"),
                    ),
                    pick(
                        format!(", at most {most} from each project"),
                        format!(", no máximo {most} por projeto"),
                    ),
                ),
            };
            let hint = pick(
                "Type a longer term to see fewer.",
                "Digite um termo mais longo para ver menos.",
            );
            format!("{start}{limit}. {hint}")
        }
        (0, true) if p.no_files => pick(
            "No file has these words in its path.",
            "Nenhum arquivo tem estas palavras no caminho.",
        )
        .into(),
        (0, true) => pick("No results.", "Nenhum resultado.").into(),
        (0, false) => pick("Searching…", "Buscando…").into(),
        (hits, done) => format!(
            "{} {} {}{}",
            count(
                hits,
                pick("result", "resultado"),
                pick("results", "resultados")
            ),
            pick("in", "em"),
            files(p.files),
            match done {
                // The other parts are sentences.
                true if p.large + p.encoding + p.unread > 0 => ".",
                true => "",
                false => pick(", searching…", ", buscando…"),
            }
        ),
    }];
    if p.done {
        for (n, one, many) in [
            (
                p.large,
                pick("skipped because of size.", "ignorado pelo tamanho."),
                pick("skipped because of size.", "ignorados pelo tamanho."),
            ),
            (
                p.encoding,
                pick("skipped because of encoding.", "ignorado pela codificação."),
                pick(
                    "skipped because of encoding.",
                    "ignorados pela codificação.",
                ),
            ),
        ] {
            if n > 0 {
                parts.push(format!("{} {}", files(n), if n == 1 { one } else { many }));
            }
        }
        if p.unread > 0 {
            parts.push(count(
                p.unread,
                pick(
                    "file or folder could not be read.",
                    "arquivo ou pasta não pôde ser lido.",
                ),
                pick(
                    "files or folders could not be read.",
                    "arquivos ou pastas não puderam ser lidos.",
                ),
            ));
        }
    }
    parts.join(" ")
}

/// Rounds up, so that a file just over a limit does not show the limit itself.
fn megabytes(bytes: &u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_language_that_the_app_has_decides() {
        let portuguese = |list: &[&str]| prefers_portuguese(list.iter().map(|l| l.to_string()));
        for list in [
            &["pt-BR"][..],
            &["pt"],
            &["PT_pt"],
            &["fr-FR", "pt-BR", "en"],
        ] {
            assert!(portuguese(list), "{list:?}");
        }
        for list in [
            &[][..],
            &["C"],
            &["", "fr"],
            &["en-BR", "pt-BR"],
            &["ptx-BR"],
        ] {
            assert!(!portuguese(list), "{list:?}");
        }
    }

    /// The only test that changes the language, because it is the same for all of them.
    #[test]
    fn numbers_follow_the_language() {
        assert_eq!(use_language(Language::English), "en");
        assert_eq!(changed_lines(1, 1234), "1 line added, 1,234 removed");
        assert_eq!(use_language(Language::Portuguese), "pt-BR");
        let texts = [
            changed_lines(1, 1234),
            changed_lines(2345678, 1),
            changed_lines(0, 0),
        ];
        let expected = [
            "1 linha adicionada, 1.234 removidas",
            "2.345.678 linhas adicionadas, 1 removida",
            "0 linhas adicionadas, 0 removidas",
        ];
        use_language(Language::English);
        assert_eq!(texts, expected);
    }
}
