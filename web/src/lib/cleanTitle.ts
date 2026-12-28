const JUNK =
  /\s*[([](official\s+(music\s+)?video|official\s+audio|official\s+lyric\s+video|lyric\s+video|lyrics?|audio|video|hd|hq|4k|visuali[sz]er)[)\]]/gi

/** A title without a leading track number or a video site's leftovers. */
export function cleanTitle(title: string): string {
  return title
    .replace(JUNK, '')
    .replace(/^\s*\d{1,3}\s*[-._)]\s+(?=\S)/, '')
    .replace(/\s+/g, ' ')
    .trim()
}

/** A genre tag with its genres apart: "rock;pop" is "rock, pop". */
export function cleanGenre(genre: string): string {
  return genre
    .split(/[;|\\,]+/)
    .map((g) => g.trim())
    .filter((g, i, all) => g && !/^(unknown|other|genre|none|misc|\(\d+\))$/i.test(g) && all.indexOf(g) === i)
    .join(', ')
}
