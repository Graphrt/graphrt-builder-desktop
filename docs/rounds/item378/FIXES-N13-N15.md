# Item 378: perbaikan N13, N14, N15 dari rerun 5

Owner setuju: tanpa ronde berbayar. Bukti di bawah dibuat **tanpa panggilan model**: tes unit, tes mesin graphrt dengan model palsu, dan replay `live_eval/use_case_replay.rs` pada rekaman rerun 5 (`brief_check/fixtures/item378-rerun5-*.yaml`). N16 sampai N19 tidak disentuh.

## Penyebab dan perbaikan (Rust, generik)

| # | Penyebab sebenarnya | Perbaikan |
| --- | --- | --- |
| N13 uc04 | Builder menulis alamat kotak surat tim ("shared mailbox support@...") ke prompt sistem langkah `llm`. Guard graphrt (`pii_guard: block`) tidak tahu milik siapa alamat itu dan menghentikan tiap iterasi: `1 email (message 1 (system))`. Langkah itu tidak perlu alamatnya (langkah kirim membaca alamat dari pengaturan). | `agent_builder/literal_contacts.rs`: dari teks langkah yang punya `pii_guard: block`, alamat surel, nomor `+`, nomor lokal Indonesia, angka panjang dan NPWP (bentuk yang sama dengan guard) diganti `[address left out]` / `[number left out]`. Dipanggil di `draft_keeping_last` sesudah `add_pii_protection`, jadi berlaku untuk build dan setiap revisi. Idempoten. |
| N14 uc08 | Plugin hanya disebut lewat `tools: [excel-csv/*]` di langkah `agent`. Cek plugin (`flow::find_missing_plugins`) hanya membaca jenis simpul, jadi plugin tidak dianggap dipakai: tidak dipasang oleh uji coba, tidak muncul "needs 1 plugin", dan run tersimpan gagal `unknown tool provider excel-csv`. | `find_missing_plugins` juga membaca penyedia tool langkah `agent` dan `tool`: penyedia yang adalah plugin katalog dan belum terpasang (atau gagal dimuat) dihitung. Penyedia bawaan (`files`, `documents`, `image`), `agents` dan server MCP tidak pernah dihitung. Dengan itu uji coba memasang plugin lebih dulu dan run menolak dengan `MissingPlugins` yang bisa dipasang, bukan gagal di langkah. |
| N15 uc02 giliran 3 | Dua hal. (1) Akar kegagalan build: permintaan "topeng data pribadi" membuat app membungkus langkah model dengan `pii-mask.mask`/`unmask`, lalu validasi menolak draf tiga kali ("these steps send data without asking the user first: Hide personal data, Put personal data back"). Dua langkah itu jalan di komputer ini tanpa model dan tidak mengirim apa pun, tetapi namanya `unmask` bukan kata baca. Model tidak bisa memperbaikinya, jadi tiga draf terbuang. (2) Harness hanya menjalankan cek permintaan sekali, sebelum giliran: `brief-check.json` rerun 5 adalah cek giliran 1, bukan cek sesudah giliran 3 (app menjalankannya lagi sesudah perubahan chat lewat `after_change`). | (1) `pii-mask.mask`, `.unmask`, `.guard` masuk `LOCAL_WORK_KINDS` (`plugins/sending.rs`). (2) Harness menjalankan cek lagi sesudah giliran bila ada permintaan yang tidak terbangun dan menulis `brief-check-final.json` serta baris `UNBUILT [...]`. Penandaan `unbuilt_N` sendiri sudah benar (`rerun4_tests`) dan tidak diubah. |

## Terbukti tanpa model

- N13: tes mesin `engine::tests::pii_guard::the_teams_own_mailbox_in_a_system_prompt_stops_the_run_until_the_app_leaves_it_out`: dokumen dengan alamat di prompt sistem gagal `pii_detected` (`message 1 (system)`), dokumen yang sama sesudah `leave_literals_out` **Succeeded**. Tes unit di `literal_contacts` memakai flow uc04 rerun 5 (alamat hilang, `{{#...item.subject#}}` utuh, idempoten) dan nomor lokal/`+`; langkah tanpa guard tidak disentuh.
- N14: tes katalog `a_plugin_named_only_in_an_agent_steps_tools_is_a_missing_plugin`: `tools: [files/*, fixture-mail/*]` melaporkan `fixture-mail`; built-in, `mcp:` dan plugin terpasang tidak.
- N15: `rerun5_tests`: flow uc02 sebelum giliran 3 dibungkus `pii-mask` dengan permintaan giliran 3 dari `use-cases.json`; tidak ada langkah `pii-mask.*` yang dihitung mengirim. Tes `the_masking_steps_the_builder_adds_send_nothing`.
- Replay rekaman: uc04 rerun 5 dijalankan lewat cek (`GRAPHRT_UC_DATA`, `GRAPHRT_REPLAY_ONLY="rerun 5"`) dengan model palsu. Replay berhenti lebih dulu di `compute_categories` (`GROUP BY "Category"` dengan alias yang sama, pada data contoh replay), sehingga langkah model tidak tercapai di replay itu. Karena itu bukti N13 ada di tes mesin di atas, bukan di replay penuh. Temuan sampingan: `category_breakdown` memakai alias sama dengan kolom di `GROUP BY` (error Binder DuckDB) pada data contoh; tidak diperbaiki di sini.
- fmt, clippy `-D warnings`, `cargo test --lib` (3484 lulus).

## Perlu ronde berbayar

- Apakah builder, diberi `[address left out]` dalam prompt, tetap menghasilkan balasan yang baik (alamat pengirim sekarang hanya dari pengaturan, bukan dari teks prompt) dan uc04 sampai run tersimpan sukses.
- Apakah uc02 giliran 3 sekarang berhasil dibangun dengan `pii-mask` terpasang (chatbot, plugin dari katalog, uji coba memasangnya) dan apakah cek sesudah giliran memuat butir `unbuilt_N` bila masih gagal (`brief-check-final.json`).
- Apakah uc08, yang memakai `excel-csv/*` di langkah agent, kini dipasang plugin-nya lewat uji coba dan menyelesaikan run tersimpan; juga apakah model memilih langkah `excel-csv.*` biasa atau tool agent.
- Skor rubrik, biaya, jumlah putaran.
