@post @gcode
Feature: Post-Processor Arc Center Modes, Chord Linearization, and Manual Pause Formatting
  As a CNC Machinist
  I want post-processor profiles to emit G90.1 absolute IJK arcs, R-format radius arcs, full chord linearization, helical-only linearization, semicolon comments, bounded line lengths, and M0 manual tool-change pauses
  So that posted G-code matches strict controller arc, comment, line-length, and manual tool-change requirements

  Scenario: Posting helical bore toolpaths in G90.1 absolute IJK mode emits G90.1 and absolute arc centers
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And a custom post-processor profile configured for absolute-ijk-g90-1 arc emission
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code emits G90.1 absolute arc mode
    And the posted G-code emits G2 or G3 arcs with absolute I and J centers matching the bore

  Scenario: Posting helical bore toolpaths in R-format arc mode emits R words without I or J center words
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And a custom post-processor profile configured for radius-r-format arc emission
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code emits G2 or G3 arcs using R radius words without I or J center words

  Scenario: Posting helical bore toolpaths with arcs disabled linearizes every arc into G1 chord moves
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And a custom post-processor profile configured for linearized-chords-no-arcs arc emission
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code emits zero G2 or G3 arc commands
    And the posted G-code emits linear cutting moves

  Scenario: Posting helical bore toolpaths with helical arcs disabled linearizes helical ramps and keeps planar arcs
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And a custom post-processor profile configured for planar-arcs-no-helix arc emission
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted G-code emits zero helical G2 or G3 arcs with Z motion
    And the posted G-code emits planar G2 or G3 arcs without Z motion

  Scenario: Posting a multi-tool setup with semicolon comments, bounded line length, and M0 tool changes formats output safely
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a setup containing generated operations that use distinct tools
    And a custom post-processor profile with semicolon comments, bounded line length, and M0 manual tool-change pause
    When I post G-code for the setup
    Then the posted G-code formats every comment with semicolon syntax
    And every posted G-code line stays within the configured maximum line length
    And the posted G-code emits M0 manual tool-change pauses between tools
