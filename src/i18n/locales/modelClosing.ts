import { defineMessages } from '../types'

/**
 * Models their vendor shut down or will shut down soon (`src/lib/modelLifecycle.json`): the note on the saved
 * default model (Connections, the builder), the note on an agent that uses one, and the run error of a step on
 * a closed model. The same facts in both languages.
 */
export const modelClosing = defineMessages(
  {
    vendors: { openai: 'OpenAI', anthropic: 'Anthropic', gemini: 'Google', deepseek: 'DeepSeek' } as Record<string, string>,
    defaultClosesTitle: (vendor: string, model: string, date: string) => `${vendor} shuts down ${model} on ${date}`,
    defaultClosedTitle: (vendor: string, model: string, date: string) => `${vendor} shut down ${model} on ${date}`,
    defaultAnsweredTitle: (vendor: string, model: string, other: string, date: string) => `Since ${date}, ${vendor} answers ${model} with ${other}`,
    defaultBefore: (model: string, replacement: string) =>
      `${model} is your default model. New agents and the builder use it. From that day on it no longer works. Switch now to ${replacement}, the model the app suggests.`,
    defaultAfter: (model: string, replacement: string) =>
      `${model} is still saved as your default model. Until you pick another one, the builder uses ${replacement} instead.`,
    defaultAnswered: (model: string, other: string) =>
      `${model} is your default model. Its answers come from ${other}, at that model’s price. Switch to ${other} so the setting says which model you get.`,
    builderUsesReplacement: (model: string, replacement: string) => `This build uses ${replacement} because ${model}, your default model, was shut down.`,
    pricesTitle: 'Price per million tokens (a token is about three quarters of a word)',
    price: (model: string, input: string, output: string) => `${model} costs ${input} for what it reads and ${output} for what it writes`,
    priceUnknown: (model: string) => `The app does not know the price of ${model}`,
    switchTo: (model: string) => `Switch to ${model}`,
    switching: 'Switching…',
    couldNotSwitch: (error: string) => `Could not switch the model. ${error}`,
    agentTitleBefore: 'A model this agent uses is being shut down',
    agentTitleAfter: 'A model this agent uses was shut down',
    agentTitleAnswered: 'Google answers a model of this agent with another one',
    agentLineCloses: (model: string, vendor: string, date: string) => `${vendor} shuts down ${model} on ${date}.`,
    agentLineClosed: (model: string, vendor: string, date: string) => `${vendor} shut down ${model} on ${date}.`,
    agentLineAnswered: (model: string, vendor: string, date: string, steps: string, other: string) =>
      `${model} is used in ${steps}. Since ${date}, ${vendor} answers it with ${other}, at that model’s price.`,
    /** What happens in each place a closed model is named, before the day and after it, with the steps there. */
    effects: {
      before: {
        step: (steps: string) => `From that day the steps that use it stop with an error (${steps}).`,
        backup: (steps: string) => `From that day it can no longer step in when the main model is down (backup of ${steps}).`,
        memory: (steps: string) => `From that day new notes are no longer added to the memory graph (memory of ${steps}).`,
        summary: (steps: string) => `From that day long conversations are shortened without a summary (summaries of ${steps}).`,
      },
      after: {
        step: (steps: string) => `The steps that use it stop with an error (${steps}).`,
        backup: (steps: string) => `As a backup it can no longer step in, so when the main model is down, the step stops with an error (backup of ${steps}).`,
        memory: (steps: string) => `New notes are no longer added to the memory graph (memory of ${steps}). The step itself goes on.`,
        summary: (steps: string) => `Long conversations are shortened without a summary (summaries of ${steps}). The step itself goes on.`,
      },
    } as Record<'before' | 'after', Record<string, (steps: string) => string>>,
    agentSuggested: (replacement: string) => `The app suggests ${replacement}.`,
    places: { step: '', backup: 'backup', memory: 'memory', summary: 'summaries' } as Record<string, string>,
    stepWithPlace: (step: string, place: string) => `${step} (${place})`,
    projectWorkflow: (workflow: string) => `In the project workflow ${workflow}`,
    projectWritten: (main: string) => `The switch also writes ${main} in the project folder.`,
    projectKept: (main: string) =>
      `The switch changes the app’s copy only. Change the model in ${main} in the project folder too, or the next change in the folder brings the old model back.`,
    projectWorkflowFiles: 'The switch does not change the project workflows above. Change the model in each of their files, then press Reload from folder.',
    projectWorkflowFilesNoSwitch: 'Change the model in the files of the workflows above, then press Reload from folder.',
    projectMainClosing: (main: string) =>
      `${main} in the project folder still uses the old model, and the next change in the folder brings it back. Change the model there, then press Reload from folder.`,
    fineTunedLost: (model: string, replacement: string) => `${model} is a model trained on your own data. ${replacement} does not have that training.`,
    projectConfigModel: (model: string) => `graphrt.yaml in the project folder sets ${model} for every AI step. Change that line, it wins over the workflow files.`,
    projectCopy: 'The app keeps a copy of this project. Change the model in the project’s files and import it again.',
    helperUses: (models: string) => `uses ${models}, which its vendor is shutting down or already shut down. Open it and switch its steps there.`,
    helperOnline: 'This agent is online and carries its helpers. After a helper is switched and released, update this agent’s online copy too.',
    onlineVersionUses: (version: number, models: string) => `The online copy still runs version ${version}, which uses ${models}.`,
    changesTitle: 'What else changes in the steps',
    changeSampling: (step: string, model: string, setting: string) => `${step}: ${model} does not take the ${setting} setting, so it is left out.`,
    changeThinking: (step: string, model: string) => `${step}: ${model} does not take a fixed thinking budget, so it is left out.`,
    changeThinkingOff: (step: string, model: string) => `${step}: ${model} does not let thinking be turned off, so that setting is left out.`,
    changeForcedTool: (step: string, model: string) => `${step}: ${model} cannot be made to call a tool, so this step reads the details from its text answer.`,
    changeEffortNone: (step: string, model: string) => `${step}: ${model} uses tools only without extra reasoning, so reasoning is set to none.`,
    changeEffortNoneSampling: (step: string, model: string) =>
      `${step}: ${model} takes a temperature only without extra reasoning, so reasoning is set to none and the temperature stays.`,
    changeEffort: (step: string, model: string, from: string, to: string) => `${step}: ${model} does not know the reasoning level ${from}, so it is set to ${to}.`,
    changeEffortRemoved: (step: string, model: string, from: string) => `${step}: ${model} does not know the reasoning level ${from}, so it is left out.`,
    changeThinkingOffTools: (step: string, model: string) => `${step}: ${model} uses tools here only without thinking, so thinking is turned off.`,
    changeThinkingOffKept: (step: string, model: string) =>
      `${step}: ${model} thinks before it answers by default. The old model did not, so thinking is turned off and the step works as before.`,
    changeJsonSchema: (step: string, model: string) =>
      `${step}: ${model} takes no JSON schema for a structured answer. On this computer the app asks it for JSON with the schema in the prompt. An online copy sends the schema, so there this step fails.`,
    changeJsonSchemaWeb: (step: string, model: string) =>
      `${step}: ${model} takes no JSON schema for a structured answer. In the editor the app asks it for JSON with the schema in the prompt. The published agent sends the schema, so there this step fails.`,
    backupThinks: (step: string, model: string) =>
      `${step}: the backup ${model} thinks before it answers. The old backup did not, and a backup has no settings of its own, so when it steps in its thinking counts in the step’s output limit.`,
    backupChange: (step: string, model: string) =>
      `${step}: the backup ${model} does not take all of this step’s settings. On this computer the app adjusts them when it steps in. An online copy sends them as they are, so there the backup may refuse the call.`,
    backupChangeWeb: (step: string, model: string) =>
      `${step}: the backup ${model} does not take all of this step’s settings, so it may refuse the call when it steps in.`,
    keptForPrefill: (step: string, model: string) =>
      `${step} stays on its model. Its prompt ends with an Assistant message, which ${model} refuses. End the prompt with a User message, then switch again.`,
    thinkingInLimit: (step: string, model: string, limit: number) =>
      `${step}: ${model} may think before it answers, and that thinking counts in the step’s limit of ${limit} tokens. The limit stays as it is. Raise it if answers come back cut off.`,
    askOwner: 'An owner of your team can switch it in Connections.',
    switchAll: 'Switch to the suggested models',
    confirmTitle: 'Switch the models of this agent?',
    confirmBody: 'The app saves the change as a new version. The old version stays in the version history and you can restore it. The new model can cost more per run.',
    confirmBodySamePrice: 'The app saves the change as a new version. The old version stays in the version history and you can restore it.',
    confirmSchedule: 'Schedules on this computer use the new version from their next run.',
    cancel: 'Cancel',
    switched: 'Switched. The old version is in the version history.',
    versionHistory: 'Version history',
    online: 'This agent is also online. The online copy keeps the old model until you update it there too.',
    onlineAfterSwitch: 'This agent is also online. Update the online copy too, so it uses the new model.',
    onlineReleaseFirst: 'The online copy runs the release in use. Check and release the new version first, then update the online copy.',
    errorHeadline: (vendor: string, model: string, date: string) => `${vendor} shut down ${model} on ${date}`,
    errorNextStep: (replacement: string) => `Open the agent and switch its steps to ${replacement} with one click, then run it again.`,
    errorNextStepWorkflow: (workflow: string, replacement: string) =>
      `Change the model to ${replacement} in the file of the project workflow ${workflow}, then run it again. The one-click switch does not change project files.`,
    errorNextStepHelper: (helper: string, replacement: string) => `Open the agent ${helper} and switch its steps to ${replacement} with one click, then run it again.`,
  },
  {
    vendors: { openai: 'OpenAI', anthropic: 'Anthropic', gemini: 'Google', deepseek: 'DeepSeek' },
    defaultClosesTitle: (vendor, model, date) => `${vendor} menutup ${model} pada ${date}`,
    defaultClosedTitle: (vendor, model, date) => `${vendor} sudah menutup ${model} pada ${date}`,
    defaultAnsweredTitle: (vendor, model, other, date) => `Sejak ${date}, ${vendor} menjawab ${model} dengan ${other}`,
    defaultBefore: (model, replacement) =>
      `${model} adalah model bawaan kamu, dipakai oleh agent baru dan builder. Mulai tanggal itu model ini tidak bisa dipakai lagi. Ganti sekarang ke ${replacement}, model yang disarankan aplikasi.`,
    defaultAfter: (model, replacement) => `${model} masih tersimpan sebagai model bawaan kamu. Sampai kamu memilih model lain, builder memakai ${replacement} sebagai gantinya.`,
    defaultAnswered: (model, other) => `${model} adalah model bawaan kamu. Jawabannya datang dari ${other}, dengan harga model itu. Ganti ke ${other} supaya pengaturanmu sesuai dengan model yang menjawab.`,
    builderUsesReplacement: (model, replacement) => `Build ini memakai ${replacement} karena ${model}, model bawaan kamu, sudah ditutup.`,
    pricesTitle: 'Harga per sejuta token (satu token kira-kira tiga perempat kata)',
    price: (model, input, output) => `${model} seharga ${input} untuk yang dibaca dan ${output} untuk yang ditulis`,
    priceUnknown: (model) => `Harga ${model} belum diketahui aplikasi`,
    switchTo: (model) => `Ganti ke ${model}`,
    switching: 'Mengganti…',
    couldNotSwitch: (error) => `Gagal mengganti model. ${error}`,
    agentTitleBefore: 'Model yang dipakai agent ini akan ditutup',
    agentTitleAfter: 'Model yang dipakai agent ini sudah ditutup',
    agentTitleAnswered: 'Google menjawab salah satu model agent ini dengan model lain',
    agentLineCloses: (model, vendor, date) => `${vendor} menutup ${model} pada ${date}.`,
    agentLineClosed: (model, vendor, date) => `${vendor} sudah menutup ${model} pada ${date}.`,
    agentLineAnswered: (model, vendor, date, steps, other) => `${model} dipakai di ${steps}. Sejak ${date}, ${vendor} menjawabnya dengan ${other}, dengan harga model itu.`,
    agentSuggested: (replacement) => `Aplikasi menyarankan ${replacement}.`,
    effects: {
      before: {
        step: (steps) => `Mulai tanggal itu langkah yang memakainya berhenti dengan error (${steps}).`,
        backup: (steps) => `Mulai tanggal itu model ini tidak bisa lagi menggantikan model utama saat model utama tidak tersedia (cadangan di ${steps}).`,
        memory: (steps) => `Mulai tanggal itu catatan baru tidak lagi masuk ke grafik memori (memori di ${steps}).`,
        summary: (steps) => `Mulai tanggal itu percakapan panjang dipendekkan tanpa ringkasan (ringkasan di ${steps}).`,
      },
      after: {
        step: (steps) => `Langkah yang memakainya berhenti dengan error (${steps}).`,
        backup: (steps) =>
          `Sebagai cadangan model ini tidak bisa lagi menggantikan model utama, jadi saat model utama tidak tersedia langkahnya berhenti dengan error (cadangan di ${steps}).`,
        memory: (steps) => `Catatan baru tidak lagi masuk ke grafik memori (memori di ${steps}). Langkahnya sendiri tetap berjalan.`,
        summary: (steps) => `Percakapan panjang dipendekkan tanpa ringkasan (ringkasan di ${steps}). Langkahnya sendiri tetap berjalan.`,
      },
    },
    places: { step: '', backup: 'cadangan', memory: 'memori', summary: 'ringkasan' },
    stepWithPlace: (step, place) => `${step} (${place})`,
    projectWorkflow: (workflow) => `Di workflow proyek ${workflow}`,
    projectWritten: (main) => `Tombol ganti juga menulis ${main} di folder proyek.`,
    projectKept: (main) =>
      `Tombol ganti hanya mengubah salinan di aplikasi. Ganti juga modelnya di ${main} di folder proyek, kalau tidak, perubahan berikutnya di folder itu mengembalikan model lama.`,
    projectWorkflowFiles: 'Tombol ganti tidak mengubah workflow proyek di atas. Ganti modelnya di masing-masing file workflow itu, lalu tekan Muat ulang dari folder.',
    projectWorkflowFilesNoSwitch: 'Ganti modelnya di file workflow di atas, lalu tekan Muat ulang dari folder.',
    projectMainClosing: (main) =>
      `${main} di folder proyek masih memakai model lama, dan perubahan berikutnya di folder itu mengembalikannya. Ganti modelnya di sana, lalu tekan Muat ulang dari folder.`,
    fineTunedLost: (model, replacement) => `${model} adalah model yang dilatih dengan data kamu sendiri. ${replacement} tidak punya pelatihan itu.`,
    projectConfigModel: (model) => `graphrt.yaml di folder proyek mengatur ${model} untuk semua langkah AI. Ganti baris itu, karena baris itu mengalahkan file workflow.`,
    projectCopy: 'Aplikasi menyimpan salinan proyek ini. Ganti modelnya di file proyek, lalu impor lagi.',
    helperUses: (models) => `memakai ${models}, yang akan atau sudah ditutup vendornya. Buka agent itu dan ganti langkahnya di sana.`,
    helperOnline: 'Agent ini berjalan online dan membawa agent pembantunya. Setelah agent pembantu diganti dan dirilis, perbarui juga salinan online agent ini.',
    onlineVersionUses: (version, models) => `Salinan online masih menjalankan versi ${version}, yang memakai ${models}.`,
    changesTitle: 'Yang ikut berubah di langkahnya',
    changeSampling: (step, model, setting) => `Di langkah ${step}, ${model} tidak menerima pengaturan ${setting}, jadi pengaturan itu dihapus.`,
    changeThinking: (step, model) => `Di langkah ${step}, ${model} tidak menerima batas berpikir yang tetap, jadi batas itu dihapus.`,
    changeThinkingOff: (step, model) => `Di langkah ${step}, ${model} tidak bisa diatur untuk tidak berpikir, jadi pengaturan itu dihapus.`,
    changeForcedTool: (step, model) => `Di langkah ${step}, ${model} tidak bisa dipaksa memanggil tool, jadi langkah ini membaca isiannya dari jawaban teks.`,
    changeEffortNone: (step, model) => `Di langkah ${step}, ${model} hanya memakai tool tanpa penalaran tambahan, jadi penalaran diatur ke none.`,
    changeEffortNoneSampling: (step, model) =>
      `Di langkah ${step}, ${model} hanya menerima temperature tanpa penalaran tambahan, jadi penalaran diatur ke none dan temperature tetap dipakai.`,
    changeEffort: (step, model, from, to) => `Di langkah ${step}, ${model} tidak mengenal tingkat penalaran ${from}, jadi diganti ${to}.`,
    changeEffortRemoved: (step, model, from) => `Di langkah ${step}, ${model} tidak mengenal tingkat penalaran ${from}, jadi pengaturan itu dihapus.`,
    changeThinkingOffTools: (step, model) => `Di langkah ${step}, ${model} hanya memakai tool di sini tanpa berpikir dulu, jadi mode berpikir dimatikan.`,
    changeThinkingOffKept: (step, model) =>
      `Di langkah ${step}, ${model} secara bawaan berpikir dulu sebelum menjawab. Model lama tidak, jadi mode berpikir dimatikan dan langkahnya bekerja seperti sebelumnya.`,
    changeJsonSchema: (step, model) =>
      `Di langkah ${step}, ${model} tidak menerima skema JSON untuk jawaban terstruktur. Di komputer ini aplikasi memintanya menjawab JSON dengan skema di prompt. Salinan online mengirim skemanya, jadi di sana langkah ini gagal.`,
    changeJsonSchemaWeb: (step, model) =>
      `Di langkah ${step}, ${model} tidak menerima skema JSON untuk jawaban terstruktur. Di editor aplikasi memintanya menjawab JSON dengan skema di prompt. Agent yang dipublikasikan mengirim skemanya, jadi di sana langkah ini gagal.`,
    backupThinks: (step, model) =>
      `Di langkah ${step}, cadangan ${model} berpikir dulu sebelum menjawab. Cadangan lama tidak, dan cadangan tidak punya pengaturan sendiri, jadi saat dipakai proses berpikirnya ikut dihitung dalam batas output langkah ini.`,
    backupChange: (step, model) =>
      `Di langkah ${step}, cadangan ${model} tidak menerima semua pengaturan langkah ini. Di komputer ini aplikasi menyesuaikannya saat cadangan dipakai. Salinan online mengirimnya apa adanya, jadi di sana cadangan bisa menolak permintaan itu.`,
    backupChangeWeb: (step, model) =>
      `Di langkah ${step}, cadangan ${model} tidak menerima semua pengaturan langkah ini, jadi cadangan itu bisa menolak permintaannya saat dipakai.`,
    keptForPrefill: (step, model) =>
      `Langkah ${step} tetap memakai model lamanya. Prompt-nya diakhiri pesan Assistant, dan ${model} menolak itu. Akhiri prompt dengan pesan User, lalu ganti lagi.`,
    thinkingInLimit: (step, model, limit) =>
      `Di langkah ${step}, ${model} bisa berpikir dulu sebelum menjawab, dan proses berpikir itu ikut dihitung dalam batas ${limit} token langkah ini. Batasnya tidak diubah. Naikkan kalau jawabannya terpotong.`,
    askOwner: 'Owner tim kamu bisa menggantinya di Koneksi.',
    switchAll: 'Ganti ke model yang disarankan',
    confirmTitle: 'Ganti model agent ini?',
    confirmBody: 'Aplikasi menyimpan perubahan ini sebagai versi baru. Versi lama tetap ada di riwayat versi dan bisa kamu pulihkan. Model baru bisa lebih mahal per run.',
    confirmBodySamePrice: 'Aplikasi menyimpan perubahan ini sebagai versi baru. Versi lama tetap ada di riwayat versi dan bisa kamu pulihkan.',
    confirmSchedule: 'Jadwal di komputer ini memakai versi baru mulai run berikutnya.',
    cancel: 'Batal',
    switched: 'Sudah diganti. Versi lama ada di riwayat versi.',
    versionHistory: 'Riwayat versi',
    online: 'Agent ini juga berjalan online. Salinan online tetap memakai model lama sampai kamu memperbaruinya juga.',
    onlineAfterSwitch: 'Agent ini juga berjalan online. Perbarui juga salinan online-nya supaya memakai model baru.',
    onlineReleaseFirst: 'Salinan online menjalankan rilis yang sedang dipakai. Cek dan rilis versi baru dulu, lalu perbarui salinan online-nya.',
    errorHeadline: (vendor, model, date) => `${vendor} sudah menutup ${model} pada ${date}`,
    errorNextStep: (replacement) => `Buka agent ini, ganti langkahnya ke ${replacement} dengan satu klik, lalu jalankan lagi.`,
    errorNextStepWorkflow: (workflow, replacement) =>
      `Ganti modelnya ke ${replacement} di file workflow proyek ${workflow}, lalu jalankan lagi. Tombol ganti satu klik tidak mengubah file proyek.`,
    errorNextStepHelper: (helper, replacement) => `Buka agent ${helper}, ganti langkahnya ke ${replacement} dengan satu klik, lalu jalankan lagi.`,
  },
)
