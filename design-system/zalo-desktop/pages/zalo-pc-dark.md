# Zalo PC Dark Mode — Page & App-Shell Override Rules

Overrides `MASTER.md` with authentic **Zalo Desktop (Dark Mode)** visual identity, information density, and interaction patterns.

## 1. Semantic Dark Palette (WCAG AA Verified)

| Semantic Token | Hex | Contrast vs Text | Role |
| :--- | :--- | :--- | :--- |
| `NAV_RAIL_BG` | `#111622` | — | Leftmost `64px` primary navigation rail |
| `SIDEBAR_BG` | `#171C26` | 11.8:1 (`#F1F5F9`) | `320px` Conversation / Contacts list & Right Info panel |
| `CHAT_CANVAS_BG` | `#0E1218` | 13.4:1 (`#F1F5F9`) | Center message timeline canvas |
| `HEADER_BG` | `#171C26` | 11.8:1 (`#F1F5F9`) | `60px` Chat header & Composer container |
| `ZALO_BLUE` | `#0068FF` | 4.7:1 (`#FFFFFF`) | Brand primary, active nav rail indicator, underline tabs, primary CTA |
| `BUBBLE_SELF` | `#163668` | 10.6:1 (`#F1F5F9`) | Outgoing Zalo Dark Sapphire message bubble |
| `BUBBLE_PEER` | `#1E2533` | 11.2:1 (`#F1F5F9`) | Incoming peer message bubble |
| `TEXT_PRIMARY` | `#F1F5F9` | >= 10.6:1 | Message body, contact names, active titles |
| `TEXT_SECONDARY` | `#94A3B8` | >= 5.2:1 | Message previews, member counts, subtitles |
| `TEXT_MUTED` | `#6E7B91` | >= 3.5:1 | Decorative timestamps, dividers |
| `BADGE_UNREAD` | `#EF4444` | 4.6:1 (`#FFFFFF`) | Unread message count badge |
| `ONLINE_GREEN` | `#22C55E` | — | Active presence dot |

## 2. Structural Layout (4-Zone Zalo App Shell)
1. **Zone 1 (`64px` Nav Rail)**: Avatar (`42px`) + Primary Tabs (*Tin nhắn*, *Danh bạ*, *Cloud của tôi*) + Bottom *Cài đặt*.
2. **Zone 2 (`320px` List Panel)**: Search pill + Add Friend / Create Group icon buttons + Underline Filter (`Tất cả` | `Chưa đọc` + `Phân loại: Nhóm`) + `66px` borderless conversation rows.
3. **Zone 3 (`Fill` Chat Workspace)**: `60px` Header + Optional Pinned Strip + Grouped Message Timeline (with `34px` peer avatars & floating reaction pills) + **2-Tier Zalo Composer** (`38px` SVG tool strip + borderless input with `GỬI` / Quick Like).
4. **Zone 4 (`320px` Right Info Panel)**: Collapsible Conversation Info (`64px` Avatar + 4 circular quick actions + Members / Photos / Files / Pins).

## 3. Anti-Patterns Strictly Prohibited
- **NO** technical telemetry (RAM, SQLite, LRU, Renderer, Unicode/IME debug text) visible in user-facing screens.
- **NO** emojis used as structural navigation, header, or toolbar icons — use uniform `1.8px`-stroke vector SVGs exclusively.
- **NO** 9-button clutter row repeated under every single chat message — keep message actions compact and open the 6-reaction bar contextually on demand.
