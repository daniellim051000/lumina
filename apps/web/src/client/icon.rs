use leptos::prelude::*;
pub fn icon(name: &str) -> impl IntoView {
    let path = match name {
        "panel" => "M3 4h18v16H3zM9 4v16",
        "star" => "M12 3l3 6 6 1-4.5 4.5 1 6-5.5-3-5.5 3 1-6L3 10l6-1z",
        "expand" => "M4 10V4h6m4 0h6v6m0 4v6h-6m-4 0H4v-6",
        "more" => {
            "M4 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0m7 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0m7 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0"
        }
        "Today" => "M5 16a7 7 0 0114 0M2 17h20M6 21h12M12 2v3M3 7l2 2m16-2-2 2",
        "Tasks" => "M3 6l2 2 4-5M3 15l2 2 4-5M12 6h9M12 15h9",
        "List" => "M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11",
        "Board" => "M3 4h5v15H3zM10 4h5v10h-5zM17 4h4v12h-4z",
        "filter" => "M3 6h18M6 12h12M9 18h6",
        "sort" => "M4 6h10M4 11h7M4 16h4M18 5v15m-3-3 3 3 3-3",
        "group" => "m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5",
        "Calendar" => "M4 6h16v15H4zM4 10h16M8 3v5m8-5v5m-8 6h3",
        "Focus" => "M9 2h6m-3 0v3m7 1 2-2M12 9v4l3 2M21 14a9 9 0 11-18 0 9 9 0 0118 0",
        "Journal" => "M5 3h14v18H6a2 2 0 01-2-2V5a2 2 0 012-2m-2 15q0-2 3-2h12M8 3v13",
        "Insights" => "M3 20h18M6 15v-4m6 8V5m6 14V9",
        "search" => "M16 16l5 5M18 10a8 8 0 11-16 0 8 8 0 0116 0",
        "plus" => "M12 5v14M5 12h14",
        "play" => "M7 4l13 8-13 8z",
        "menu" => "M4 6h16M4 12h16M4 18h16",
        "check" => "M4 12l5 5L20 6",
        "chevron" => "m9 5 7 7-7 7",
        "back" => "m15 5-7 7 7 7",
        "down" => "m6 9 6 6 6-6",
        "folder" => "M3 6h7l2 2h9v12H3z",
        "flag" => "M5 21V4q4-3 8 0t7 0v9q-4 3-8 0t-7 0",
        "settings" => "M4 6h6m4 0h6M4 12h10m4 0h2M4 18h2m4 0h10M10 3v6m4 0v6m-8 0v6",
        "leaf" => "M4 19Q1 7 20 3q1 17-13 16m-3 3L15 9",
        "lock" => "M5 10h14v11H5zM8 10V7a4 4 0 018 0v3",
        "pause" => "M8 5v14m8-14v14",
        "bulk" => "m2 12 4 4L17 5m-7 10 3 3L23 8",
        _ => "M5 12h14m-5-5 5 5-5 5",
    };
    view! {
        <svg
            class="icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.65"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <path d=path />
        </svg>
    }
}
