/** Turning embedding off should leave the selected subtitles beside the video instead. */
export function subtitleFilesAfterEmbedToggle(embedSubtitles: boolean, writeSubtitles: boolean): boolean {
  return embedSubtitles ? writeSubtitles : true;
}
