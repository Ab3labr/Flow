import type {
  CalendarEventView,
  HomeMiniBoxId,
  PowerState,
  Track,
  WeatherLocation,
  WeatherSnapshot,
} from "../../services";
import { MusicCard } from "../MusicCard";
import { DotMatrixClock } from "./DotMatrixClock";
import { HOME_CONTENT_HEIGHT } from "./homeLayout";
import { MiniBoxContainer } from "./MiniBoxContainer";

export function HomeView({
  musicActive,
  track,
  playing,
  progress,
  volume,
  activeMiniBox,
  onSelectMiniBox,
  events,
  calendarLoading = false,
  calendarError = null,
  eventNotice = null,
  power,
  weather,
  onPlayingChange,
  onSkip,
  onScrub,
  onScrubCommit,
  onVolumeChange,
  onAddEvent,
  onJoinEvent,
  onEditEvent,
  onRefreshWeather,
  onSetupWeather,
  onWeatherAttribution,
}: {
  musicActive: boolean;
  track: Track | null;
  playing: boolean;
  progress: number;
  volume: number;
  activeMiniBox: HomeMiniBoxId;
  onSelectMiniBox: (id: HomeMiniBoxId) => void;
  events: CalendarEventView[];
  calendarLoading?: boolean;
  calendarError?: string | null;
  eventNotice?: { kind: "success" | "error"; text: string } | null;
  power: PowerState | null;
  weather: {
    enabled: boolean;
    location: WeatherLocation | null;
    snapshot: WeatherSnapshot | null;
    loading: boolean;
    error: string | null;
  };
  onPlayingChange: (playing: boolean) => void;
  onSkip: (direction: number) => void;
  onScrub: (progress: number) => void;
  onScrubCommit: (progress: number) => void;
  onVolumeChange: (volume: number) => void;
  onAddEvent: () => void;
  onJoinEvent: (event: CalendarEventView) => void;
  onEditEvent: (event: CalendarEventView) => void;
  onRefreshWeather: () => void;
  onSetupWeather: () => void;
  onWeatherAttribution: () => void;
}) {
  return (
    <div className="flex items-stretch gap-2" style={{ height: HOME_CONTENT_HEIGHT }}>
      <div className="h-full min-w-0 flex-1">
        {musicActive && track ? (
          <MusicCard
            track={track}
            playing={playing}
            progress={progress}
            volume={volume}
            onPlayingChange={onPlayingChange}
            onSkip={onSkip}
            onScrub={onScrub}
            onScrubCommit={onScrubCommit}
            onVolumeChange={onVolumeChange}
          />
        ) : (
          <DotMatrixClock />
        )}
      </div>
      <MiniBoxContainer
        active={activeMiniBox}
        onSelect={onSelectMiniBox}
        events={events}
        calendarLoading={calendarLoading}
        calendarError={calendarError}
        eventNotice={eventNotice}
        power={power}
        weather={weather}
        onAddEvent={onAddEvent}
        onJoinEvent={onJoinEvent}
        onEditEvent={onEditEvent}
        onRefreshWeather={onRefreshWeather}
        onSetupWeather={onSetupWeather}
        onWeatherAttribution={onWeatherAttribution}
      />
    </div>
  );
}
