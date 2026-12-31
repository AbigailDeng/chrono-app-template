import { memo } from 'react'
import Svg, { Circle, Defs, G, LinearGradient, Path, Rect, Stop } from 'react-native-svg'
import type { Poster } from './posters'

const skies = {
  lake: ['#68B4C9', '#FFE0A1', '#F59169'],
  dunes: ['#558AAA', '#F6AD80', '#F58049'],
  forest: ['#78B0A3', '#FFE996', '#F1B658'],
}

function Pines({ color, trees }: { color: string; trees: [number, number, number][] }) {
  return (
    <G fill={color}>
      {trees.map(([x, ground, scale]) => (
        <Path
          key={x}
          transform={`translate(${x} ${ground}) scale(${scale})`}
          d="M0 -100 L-10 -71 -5 -74 -17 -49 -11 -51 -24 -24 -15 -29 -29 -5 -2 -10 -2 0 2 0 2 -10 28 -4 14 -29 22 -26 10 -53 16 -48 5 -75 10 -71Z"
        />
      ))}
    </G>
  )
}

function Lake() {
  return (
    <>
      <Path fill="#C87861" d="M0 225L76 150 94 158 131 131 223 213 318 162 415 227 510 144 600 193V295H0Z" />
      <Path fill="#716886" d="M0 191L94 161 145 188 236 103 269 147 287 140 403 274H0ZM341 279L473 177 496 190 600 110V280Z" />
      <Path fill="#FFC795" d="M236 103L209 166 199 155 150 202 165 170ZM287 140L274 179 261 161ZM473 177L420 245 399 237ZM600 110L518 225 532 164Z" />
      <Path fill="#FFEDC4" d="M236 103L224 138 213 133 187 149ZM236 103L269 147 247 136 244 146ZM600 110L549 169 553 147Z" />
      <Path fill="#3D6277" d="M0 132L85 174 138 218 195 208 319 276H0ZM378 272L448 238 506 224 600 178V277Z" />
      <Path fill="#194D57" d="M0 201L46 206 154 250 232 273H0ZM434 277L536 244 600 225V283Z" />
      <Rect y={270} width={600} height={230} fill="url(#water)" />
      <Path fill="#FBBB77" d="M295 270H484L380 276 437 278 373 282 459 286 364 290 407 295 318 294 357 289 285 286 354 280 305 278 346 275Z" />
      <Path stroke="#FFE9AA" strokeLinecap="round" strokeWidth={3} d="M294 270H452M358 277H416M327 283H380M391 289H443M330 298H393M355 305H370M382 312H425M341 322H368M395 333H430" />
      <Path stroke="#94C8C0" strokeWidth={2} d="M0 282H237M170 299H290M241 320H304M468 294H574M79 335H225M401 361H549M128 372H328" />
      <G transform="translate(312 322)">
        <Path fill="#FFF6D6" d="M-22 -3L1 -46V-4Z" />
        <Path fill="#F3683E" d="M4 -39L17 -4H4Z" />
        <Path fill="#123E47" d="M-25 0H22L15 7H-17Z" />
        <Path fill="#FFF6D6" opacity={0.45} d="M-17 10H11L4 14 -2 26Z" />
      </G>
      <Path fill="#17444A" d="M0 293L68 316 101 345 240 374 0 397ZM600 292L532 332 474 351 439 364 600 384Z" />
      <Pines color="#17444A" trees={[[19,326,1.47],[66,338,.94],[94,352,.6],[132,363,.52],[149,365,.32],[509,353,.53],[535,343,.61],[566,335,1.2],[592,319,1.48]]} />
      <Path fill="#102F36" d="M0 344Q158 393 329 438L600 350V500H0Z" />
      <Pines color="#102F36" trees={[[16,375,1.43],[62,384,.75],[85,392,.91],[552,393,.84],[591,381,1.74]]} />
    </>
  )
}

function Dunes() {
  return (
    <>
      <Path fill="#B4564D" d="M0 227L64 217 90 157 144 157 161 181 180 183 188 229 273 272 431 252 528 205 548 174 600 166V348H0Z" />
      <Path fill="#E37C4D" d="M90 157L116 157 108 231 145 240 0 248 64 217ZM548 174L571 170 565 236 492 229 528 205Z" />
      <Path fill="#FFC371" d="M0 217C198 197 331 313 600 219V500H0Z" />
      <Path fill="#E8874D" d="M600 220C371 249 313 332 0 257V500H600Z" />
      <Path fill="#A84139" d="M600 220C544 243 587 271 403 283L600 328Z" />
      <Path fill="#FFBF62" d="M0 300C180 308 208 205 309 193C292 235 505 300 600 307V500H0Z" />
      <Path fill="#BA5036" d="M309 193C219 240 463 268 247 373L530 366 600 307C505 300 292 235 309 193Z" />
      <Path fill="#F78F45" d="M0 357C191 377 409 266 481 277C481 357 595 355 600 362V500H0Z" />
      <Path fill="#88372D" d="M481 277C384 311 414 329 256 389L600 406V362C535 358 472 319 481 277Z" />
      <Path fill="none" stroke="#AB502C" strokeLinecap="round" strokeWidth={4} strokeDasharray="4 13" d="M90 382Q160 349 292 348T434 301" />
      <Path fill="#552839" d="M0 322Q90 334 175 377T600 340V500H0Z" />
    </>
  )
}

function Forest() {
  return (
    <>
      <Path fill="#9FA55B" d="M0 162Q151 184 363 298L600 150V500H0Z" />
      <Pines color="#768D56" trees={[[67,301,1.8],[134,305,1.9],[174,308,1.42],[211,309,1.58],[255,311,.9],[294,318,.8],[391,320,1.06],[419,283,1.44],[480,287,1.81],[536,282,2.22]]} />
      <Path fill="#527A52" d="M0 253L351 317 600 230V500H0Z" />
      <Pines color="#2B6250" trees={[[57,366,3.61],[115,331,2.53],[194,352,1.38],[481,351,2.41],[546,342,3.47]]} />
      <Path fill="#FFF2AC" opacity={0.32} d="M384 102L108 355 210 366ZM384 102L238 363 278 366ZM384 102L317 352 359 353Z" />
      <Path fill="#83A051" d="M0 343Q255 364 360 317Q553 320 600 274V500H0Z" />
      <Path fill="#FFD888" d="M349 317C403 332 179 334 310 367S262 449 145 500H419C518 411 444 383 347 364S435 334 349 317Z" />
      <Path fill="#204F43" d="M0 292Q181 363 256 439L435 402Q502 327 600 327V500H0Z" />
      <Pines color="#143C37" trees={[[19,429,4.7],[113,391,1.94],[162,390,.92],[483,390,1.43],[578,415,4.7]]} />
    </>
  )
}

export const Artwork = memo(function Artwork({ scene = 'lake', thumbnail = false }: { scene?: Poster['artwork']; thumbnail?: boolean }) {
  const [top, light, horizon] = skies[scene]
  return (
    <Svg width="100%" height="100%" viewBox="0 0 600 500" preserveAspectRatio="xMidYMid slice">
      <Defs>
        <LinearGradient id="sky" x2="0%" y2="100%">
          <Stop offset="0%" stopColor={top} />
          <Stop offset="33%" stopColor={light} />
          <Stop offset="53%" stopColor={horizon} />
        </LinearGradient>
        <LinearGradient id="water" x2="0%" y2="100%">
          <Stop offset="0%" stopColor="#6BAEAC" />
          <Stop offset="75%" stopColor="#115964" />
        </LinearGradient>
        <LinearGradient id="shade" x2="0%" y2="100%">
          <Stop offset="58%" stopColor="#071A21" stopOpacity={0} />
          <Stop offset="96%" stopColor="#071A21" stopOpacity={0.83} />
        </LinearGradient>
      </Defs>
      <Rect width={600} height={500} fill="url(#sky)" />
      <Circle cx={385} cy={160} r={97} fill="#FFEDAE" opacity={0.31} />
      <Circle cx={385} cy={160} r={65} fill="#FFFADE" />
      <Path fill="#FFF6D2" opacity={0.82} d="M0 109L155 114 0 125ZM600 91L390 85 600 79ZM436 133L600 127V137Z" />
      <Path stroke="#283F46" strokeWidth={3.5} fill="none" strokeLinecap="round" d="M285 102Q297 103 302 111Q304 103 317 99M322 79Q331 82 333 87Q335 81 344 79M260 77Q267 77 271 82Q272 77 280 75" />
      {scene === 'forest' ? <Forest /> : scene === 'dunes' ? <Dunes /> : <Lake />}
      {!thumbnail && <Rect width={600} height={500} fill="url(#shade)" />}
    </Svg>
  )
})
