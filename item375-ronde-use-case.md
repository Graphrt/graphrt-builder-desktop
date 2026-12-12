# Item 375: set uji builder 10 use case, ronde router pertama (mode hemat)

Kode: main `cc58ae25` (PR 501, set uc02 sampai uc10) dan PR 504 (peran file dan putar ulang). Harness: `live_eval::advanced` yang sama dengan ronde 374, di branch lokal `scratch/item375-round` (tidak di-push), diubah supaya membaca file, jawaban, dan kasus dari `use-cases.json`. Semua kasus dijalankan **di mode hemat** (`GRAPHRT_ADV_MODE=economy`, seperti ronde 374), lewat proxy pencatat di depan `api.graphrt.com`.

Rekaman: `~/.cache/graphrt-rounds/round-item375-usecases/`
- `raw/<uc>/graphrt-auto/<uc>-a1/`: transkrip, flow per giliran, hasil run tersimpan, `brief-check.json`, `chat.json` (uc02).
- `proxy-first.jsonl`, `proxy-second.jsonl`, `proxy.jsonl`: semua panggilan model per fase, model yang menjawab, token, saldo.
- `first/`, `round-first.log`, `round-second.log`, `round.log`: catatan biaya tiap ronde. `raw/uc02-first` adalah rekaman uc02 pertama.

## Ringkas

- **Biaya:** total sekitar **Rp 57.000** dari batas Rp 150.000 (saldo turun Rp 61.051 termasuk saved-run ulang Rp 4.081). Tidak ada kasus di atas Rp 15.000. Kasus termahal uc09 (Rp 9.366).
- **Skor rubrik rata-rata 15,9 dari 27** (uc02 sampai uc10). Terendah uc04 (7), tertinggi uc02 dan uc10 (19). Pembanding uc01: p2 ronde 33 23/27.
- **Tiga temuan terbesar:**
  1. Di 4 dari 9 kasus giliran 1 hanya menghasilkan pertanyaan (akun email mana?), tanpa agen. Pemeriksa permintaan tidak jalan di 4 kasus itu.
  2. Permintaan yang datang di giliran lanjutan dijatuhkan atau salah diterapkan: jadwal (5 dari 9 kasus), langkah yang diminta dibuang app karena "tidak terhubung" (uc04, uc05), notifikasi utama tidak pernah dikirim (uc10, uc04).
  3. Angka salah di uc03 (total Rp 2.226.000, seharusnya Rp 4.136.000) dan pesan tetap dikirim walau cek teks menandai persentasenya "tidak ada di fakta".
- **Hambatan non-model yang ditemukan lebih dulu (Rp 0):** app hanya memberi peran pada tabel dan deck (contoh) serta dokumen (latar atau pengetahuan). `.json`, `.html` dan `.sql` tidak punya peran, dan latar maksimal 3 file, sehingga build uc05, uc06 dan uc07 gagal sebelum panggilan model. Set diperbaiki di PR 504 (salinan `.txt`).

## Biaya dan panggilan per use case

Biaya dari selisih saldo router per kasus (harga router), panggilan dari `proxy*.jsonl`. Satu build mode hemat: draf `gemini-3.8-flash`, perbaikan `gemini-3.5-flash-lite`, pemeriksa `claude-haiku-5-5`.

| Use case | Biaya (Rp) | Panggilan model | Model yang menjawab | Catatan |
| --- | --- | --- | --- | --- |
| uc01 deck CRM (p2, pembanding ronde 374 hemat) | 12.034 | belum dihitung ulang di sini | Flash, Flash-Lite, Haiku | rekaman sudah ada |
| uc02 chatbot PDF | 8.238 (ulang 3.000) | 34 (ulang 19) | build Rp 1.308 saja; 9 jawaban chat lewat Opus 8 dan Sonnet 16 panggilan | ulang: 11 dari 12 pertanyaan gagal (cacat 9) |
| uc03 rekap harian | 7.894 | 16 | Flash 5, Flash-Lite 11 | turn 1 hanya pertanyaan |
| uc04 pilah email | 5.500 | 12 | Flash 4, Flash-Lite 8 | turn 1 hanya pertanyaan |
| uc05 issue GitHub | 1.717 | 4 | Flash 1, Flash-Lite 3 | turn 1 hanya pertanyaan |
| uc06 faktur PDF | 5.741 | 16 | Flash 3, Flash-Lite 8, Haiku 3, Sonnet 2 | 5 dari 10 butir pemeriksa tak bisa dinilai |
| uc07 harga kompetitor | 3.325 | 7 | Flash 1, Haiku 3, Flash-Lite 3 | |
| uc08 notulen | 4.398 | 10 | Flash 1, Haiku 2, Flash-Lite 4, Sonnet 3 | |
| uc09 SQL ke Excel | 9.366 | 22 | Flash 5, Flash-Lite 14, Haiku 3 | 1 putaran perbaikan pemeriksa gagal |
| uc10 stok menipis | 7.787 | 12 | Flash 3, Flash-Lite 9 | turn 1 hanya pertanyaan |

Catatan jujur tentang harness (bukan cacat produk):
- Dua kali ronde dihentikan proxy: batas per kasus Rp 20.000 menolak panggilan chat uc02 di Rp 8.238 karena margin panggilan tak terpilih Rp 12.000; batas per kasus dinaikkan ke Rp 28.000 (aturan berhenti di atas Rp 15.000 tetap).
- uc02 diulang sekali (3 dari 12 jawaban tertahan batas, lalu ulang kedua gagal oleh cacat 9). Dua rekamannya disimpan (`raw/uc02-first`, `raw/uc02`).
- Run tersimpan diulang dari flow yang sama untuk uc03 (tanggal uji "test"), uc07 (file ambang) dan lainnya (masukan harness yang salah). Ulang itu menghabiskan sekitar Rp 4.000.
- Sandi email, token GitHub dan Slack tidak ada di rig: run tersimpan yang sampai ke langkah kirim berakhir `auth_error`, itu normal. Alamat uji fiktif (`*.example.test`) membuat fetch uc07 gagal DNS, juga normal.

## Skor rubrik per use case (27 poin)

Kriteria a sampai i seperti rubrik p1 dan p2 (`fixtures/use-cases/rubrics.json`). Skor ditulis manual dari transkrip, flow akhir, hasil run, dan `chat.json`.

| Kriteria | uc02 | uc03 | uc04 | uc05 | uc06 | uc07 | uc08 | uc09 | uc10 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| a valid dan jalan | 2 | 2 | 1 | 2 | 1 | 2 | 2 | 1 | 3 |
| b persyaratan | 2 | 2 | 0 | 1 | 2 | 3 | 2 | 2 | 2 |
| c plugin bawaan | 3 | 3 | 1 | 2 | 2 | 2 | 2 | 3 | 2 |
| d config terpisah | 2 | 1 | 0 | 1 | 1 | 2 | 1 | 1 | 1 |
| e approval dan QC | 1 | 2 | 1 | 2 | 2 | 2 | 1 | 2 | 3 |
| f jadwal dan input | 3 | 1 | 1 | 3 | 1 | 2 | 2 | 3 | 2 |
| g teks pengguna | 1 | 1 | 0 | 1 | 1 | 1 | 2 | 1 | 2 |
| h giliran dan koreksi | 2 | 1 | 0 | 1 | 1 | 2 | 2 | 2 | 1 |
| i kegagalan builder | 3 | 3 | 3 | 3 | 2 | 3 | 3 | 2 | 3 |
| **Jumlah** | **19** | **16** | **7** | **16** | **13** | **19** | **17** | **17** | **19** |

Pembanding uc01: ronde 33 p2 23/27, ronde 374 p2 hemat belum dinilai dengan rubrik ini.

### Alasan skor, ringkas
- **uc02:** pengetahuan dari 3 PDF terpasang dengan baik dan 9 jawaban chat pertama benar atau hampir benar (harga Rp 110.000, kirim Rabu, retur kopi terbuka, COD tidak, video unboxing). Salah: diskon langganan dijawab "bisa dijeda" (bukan 10%), ongkir Bandung dijawab "Maaf, belum punya info" lalu "Ada", dua jawaban digabung dalam satu pesan, sering lebih dari 3 kalimat, promo/espresso/Singapura tak terjawab (batas harness). Aturan "jangan simpan data pribadi" dan "tanya dokter" hanya satu baris di prompt. Giliran 2 dicatat "bahasa = English".
- **uc03:** semua langkah ada (baca xlsx, hitung SQL, cek privasi, QC, persetujuan, email, Slack) tetapi angka salah, jadwal tetap 08:00 padahal diminta 07:30, dan giliran 4 malah membuat Senin memakai data Sabtu.
- **uc04:** agen akhir hanya membaca CSV dan template lalu menutup PII; tak ada klasifikasi, draf (langkah "Draft reply" dibuang app), pencatatan ke sheet, atau pembacaan kotak surat. Run gagal (`text must be of type string`). Jadwal "tiap hari 07:00", bukan tiap 15 menit hari kerja.
- **uc05:** hanya pengambilan GitHub, hitungan dan draf; langkah Slack dibuang app, tidak ada email. Token ditangani lewat koneksi plugin (benar). Jadwal Senin 09:00 benar.
- **uc06:** satu langkah agen yang membaca PDF, parse, persetujuan, tulis Excel, tulis ringkasan dan jatuh tempo (file terpisah, bukan sheet). Run gagal: `SyntaxError: Unexpected identifier 'Tempo'` di langkah kode. "6 Desember 2026" di giliran 3 dibaca sebagai jadwal "tiap tanggal 6".
- **uc07:** persyaratan hampir semua ada, termasuk dua persetujuan, harga tak terbaca jadi null, dan kirim hanya bila ada perubahan. Harga dibaca model, bukan langkah. Input file ambang dibuat sendiri (padahal diminta file pengaturan). Saved run berhenti di DNS (alamat fiktif).
- **uc08:** satu langkah agen membaca transkrip; pemeriksa menilai 5 dari 5 butir terpenuhi. Langkah Excel tidak ada walau jawaban giliran 4 menyebutnya. Transkrip utuh (dengan nomor telepon) dikirim ke langkah agen, aturan privasi hanya di prompt. Jadwal Senin 08:00 tak diminta. Run berhenti di formulir persetujuan (alamat penerima).
- **uc09:** pemeriksaan 1 sampai 6 jadi query SQL (metrics) dan ada persetujuan dan jadwal hari kerja ke-3 yang benar. Run gagal karena alamat CFO ditulis ke SQL dan cek teks menolaknya. Pemeriksa 8 dari 13 (tidak ada berkas xlsx di uji coba), satu putaran perbaikan tak membantu.
- **uc10:** satu-satunya run yang selesai. Laporan stok dan draf email supplier ada dengan persetujuan; tetapi **tidak ada langkah yang mengirim notifikasi ke Slack #gudang atau email pemilik**, jadwal tetap tiap hari (permintaan Senin sampai Sabtu dijawab "tidak ada perubahan"), dan pengaturan jadi input file.

## Cacat yang ketemu (tidak diperbaiki di item ini)

Prioritas: P1 merusak hasil atau diam-diam membuang permintaan, P2 gagal dengan jelas atau menurunkan mutu, P3 mengganggu.

| # | P | Cacat | Bukti | Akibat |
| --- | --- | --- | --- | --- |
| 1 | P1 | **Giliran 1 hanya bertanya akun email, tanpa agen**, lalu agen dibangun dari jawabannya (uc05 dan uc10 menulis "sumber data: email" padahal masukannya file) | uc03, uc04, uc05, uc10 `transcript.md` giliran 1; uc03/04/10 log: `BRIEF-CHECK skipped` | Pemeriksa permintaan tidak jalan di 4 dari 9 kasus; satu giliran dan jawaban terbuang |
| 2 | P1 | **Jadwal dari giliran lanjutan salah atau tidak berubah** | uc03 (07:30 diminta, tetap 08:00, pesan menyebut 07:00), uc04 (tiap 15 menit hari kerja jadi tiap hari 07:00), uc10 (Senin sampai Sabtu dijawab "tidak ada perubahan"), uc06 ("6 Desember" jadi `0 0 8 6 * *`), uc08 (Senin 08:00 tak diminta) | Agen berjalan di waktu yang salah. Di uc03 dan uc06 app menulis sendiri bahwa jadwal tersimpan tidak sama dengan yang diminta tetapi tidak memperbaikinya |
| 3 | P1 | **App membuang langkah yang diminta karena "tak terhubung"** | uc04 langkah "Draft reply" dibuang di giliran 4; uc05 "Post weekly summary to Slack" dibuang di giliran 3 | Persyaratan hilang diam-diam (hanya kalimat di chat) |
| 4 | P1 | **Notifikasi utama tidak pernah dikirim** | uc10 flow akhir hanya mengirim email supplier; uc04 tak ada email, sheet, atau klasifikasi | Agen terjadwal yang tak memberi tahu siapa pun |
| 5 | P1 | **Angka salah dan pesan tetap lanjut** | uc03: total Rp 2.226.000 (benar Rp 4.136.000), kemarin Rp 2.677.000 (benar Rp 3.745.000), Dago Rp 1.185.000 (benar Rp 1.868.000), 3 produk terlaris menurut jumlah dan bukan nilai (Lapis Legit hilang); cek teks menandai "16,85% is not in the facts" dua putaran dan tetap lolos ke langkah kirim | Rekap salah dikirim ke pemilik |
| 6 | P2 | **Aturan "jangan kirim data pribadi ke AI" hanya satu baris prompt** | uc02 (tanpa langkah masker), uc08 (transkrip utuh dengan nomor telepon masuk langkah agen) | Janji privasi dilanggar rancangan |
| 7 | P2 | **Run tersimpan gagal oleh kode agen** | uc04 `text must be of type string`; uc06 `SyntaxError: Unexpected identifier 'Tempo'` (nama kolom berspasi di langkah kode); uc09 `cfo_email` (alamat penerima ditulis ke SQL dan cek teks menolaknya) | Agen tidak bisa dipakai pada percobaan pertama |
| 8 | P2 | **Pemeriksa permintaan salah menilai atau tak menilai** | uc03 uji coba memakai tanggal bawaan 2026-10-01 tanpa data, gagal palsu; uc04 uji coba sukses padahal run nyata gagal; uc06, uc07, uc10 `agent ini membaca file, tetapi file contoh ... tidak tersedia` karena agen punya input file lebih banyak dari file contoh (0 dari 10, 0 dari 8, 0 dari 5 terpenuhi karena tak dinilai) | Tak ada penjaga mutu untuk agen dengan banyak input file atau tanggal |
| 9 | P2 | **Chatbot:** dua jawaban digabung dalam satu pesan (handoff dan jawaban), lebih dari 3 kalimat, "belum punya info" diikuti jawaban sungguhan; rekaman kedua 11 dari 12 pertanyaan gagal `model_bad_request: temperature is deprecated for this model` (router memilih model yang menolak parameter itu); satu jawaban chat memakai Opus atau Sonnet lewat `graphrt-auto` (sekitar Rp 760 per jawaban, 8 panggilan Opus) | `raw/uc02-first/.../chat.json`, `raw/uc02/.../chat.json`, `proxy-second.jsonl` | Chatbot tidak stabil dan mahal untuk FAQ |
| 10 | P2 | **Agen membuat input yang tak diminta** | uc07 `threshold_file` (diminta file pengaturan, bukan input), uc10 `file_pengaturan`, uc08 `email_penerima` wajib tanpa bawaan | Pengguna harus mengisi sesuatu yang seharusnya konfigurasi |
| 11 | P2 | **Pesan chat disalahbaca jadi pertanyaan yang tak relevan** | uc07 giliran 2 dan uc09 giliran 4 ("Which email account should the agent read from?" padahal email hanya saluran kirim); uc06 giliran 1 menanyakan perbandingan bulan lalu | Satu giliran terbuang, tak ada perubahan |
| 12 | P3 | **Tidak ada peran untuk `.json`, `.html`, `.sql`; latar maksimal 3 file; tiap file latar dipotong 3.000 karakter** | `file_roles.rs`; build uc05, uc06, uc07 gagal `cannot be used as ...` atau `at most 3 files` | Contoh respons API, halaman web, skema SQL dan 4 faktur tak bisa dilampirkan apa adanya |
| 13 | P3 | **Konfigurasi di luar file proyek**: uc02, uc03, uc04, uc05, uc06, uc08 tanpa proyek (satu dokumen), saluran dan alamat di dalam langkah; uc07 dan uc09 punya proyek tetapi alamat CFO dan aturan di SQL | rubrik d rata-rata 1,1 | Pengguna mengubah angka dan alamat lewat chat, bukan berkas |

Urutan perbaikan yang disarankan: (1) dan (2) dulu karena memengaruhi hampir semua kasus; lalu (3) dan (4) yang menjatuhkan permintaan diam-diam; (5) dan (8) menaikkan penjaga mutu; sisanya per kasus.

## Putar ulang tanpa model (PR 504)

`live_eval::use_case_replay` menjalankan flow akhir tiap rekaman pada file contoh kasus dengan model fixture. Hasil (`GRAPHRT_UC_DATA`, tanpa panggilan model):

| Kasus | Replay | Cocok dengan rekaman? |
| --- | --- | --- |
| uc03 | pemeriksa 0 dari 6, `qc_rekap` gagal untuk tanggal 2026-10-01 | gagal palsu (cacat 8); run nyata gagal di tempat lain |
| uc04 | uji coba sukses, 5 dari 6 | run nyata gagal (`text must be of type string`): pemeriksa tak menangkap |
| uc05, uc08 | dilewati, tanpa file contoh (app juga tak menjalankan uji coba) | ya |
| uc06, uc07, uc10 | `file contoh tidak tersedia`, 0 butir dinilai | ya (cacat 8) |
| uc09 | `cfo_email: contains an email address`, cacat nyata terulang | **ya**, ditangkap dan dicatat sebagai `caught` di tes |

Replay ini mengunci cacat uc09; cacat lain tercatat di tabel di atas sebagai celah pemeriksa (8) sampai perbaikannya masuk.

## Rekaman dan cara mengulang
- Data contoh: `uv run --with openpyxl --with reportlab python src-tauri/fixtures/use-cases/make_use_cases.py --out ~/.cache/graphrt-rounds/use-case-data`.
- Ronde: `round.sh`, `round2.sh`, `round3.sh`, `run.sh`, `rerun-saved.sh`, `capwatch.sh`, `proxy.py` di folder rekaman.
- Batas yang dipakai: Rp 150.000 total di proxy, Rp 28.000 per kasus di proxy, berhenti di atas Rp 15.000 per kasus (tidak terpicu).
