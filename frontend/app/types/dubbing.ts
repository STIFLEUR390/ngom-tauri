export type JobStatus =
  | 'queued'
  | 'ingesting'
  | 'separating_audio'
  | 'transcribing'
  | 'translating'
  | 'ready_for_review'
  | 'synthesizing'
  | 'mixing'
  | 'completed'
  | 'failed'

export interface SpeakerProfile {
  id: string
  label: string
  reference_audio_url: string | null
  reference_text: string | null
  total_duration_sec: number
}

export interface TranscriptSegment {
  id: number
  start: number
  end: number
  speaker_id: string
  original_text: string
  translated_text: string
  phonetic_text?: string | null
  speed_ratio: number | null
}

export interface DubbingJob {
  id: string
  status: JobStatus
  progress: number
  current_step: string
  source_type: string
  source_url: string | null
  source_lang: string
  target_lang: string
  translation_provider: string
  auto_render: boolean
  speakers: SpeakerProfile[]
  segments: TranscriptSegment[]
  original_video_url: string | null
  dubbed_video_url: string | null
  audio_wav_url: string | null
  subtitle_srt_url: string | null
  subtitles_already_translated: boolean
  tts_engine: string | null
  neutts_model: string | null
  kokoro_voice: string | null
  burn_subtitles: boolean
  max_speedup_ratio: number | null
  ducking_db: number | null
  pronunciation_lexicon?: Record<string, string> | null
  error: string | null
  created_at: string
  updated_at: string
}
