@sketches @typography
Feature: Outline and Single-Line Engraving Typography
  As a Signmaker
  I want outline typography to produce closed letter shapes with inner islands and single-line engraving typography to produce open single-pass strokes
  So that I can carve filled or V-carved lettering and scribe crisp single-pass markings

  Scenario: Placing outline typography produces closed letter shapes with inner counter islands
    Given a pure-2D sketch prepared for lettering
    When I place outline typography containing letters with enclosed counters at a generated height
    Then the sketch produces closed letter shapes scaled to the generated height
    And each letter with an enclosed counter contains the expected number of inner islands

  Scenario: Placing single-line engraving typography produces open single-pass strokes
    Given a pure-2D sketch prepared for lettering
    When I place single-line engraving typography at a generated height
    Then the typography produces open single-pass strokes with no filled outline regions
    And the engraved strokes match the generated lettering height within tolerance
