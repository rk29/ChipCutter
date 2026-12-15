@simulation @backplot
Feature: Standalone Backplot Radius-Mode Arcs, Incremental Rotary Motion, Canned Cycles, Headers, and Hazardous Codes
  As a CNC Machinist
  I want standalone G-code backplot to interpret radius-mode arcs, incremental and inverse-time rotary motion, Fusion-style inch and cylindrical stock headers, and initial-plane versus retract-plane canned drilling cycles while warning on impossible arcs, malformed cycles, and hazardous controller codes
  So that third-party and hand-edited G-code programs are thoroughly checked before reaching the machine

  @ignore
  Scenario: Backplotting radius-mode minor and major circular arcs traces accurate sweep geometry without crashes
    Given an external G-code program with r-mode-minor-and-major-arcs
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then both minor and major radius-mode arcs sweep their programmed paths accurately
    And standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

  @ignore
  Scenario: Opening an external G-code program with impossible radius-mode arcs reports line-numbered arc diagnostics
    Given an external G-code program with invalid-r-arc-faults
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports line-numbered diagnostics for oversized-chord and full-circle radius-mode arcs

  @ignore
  Scenario: Backplotting incremental positioning and inverse-time rotary feedrate programs computes accurate motion and cycle time
    Given an external G-code program with incremental-and-inverse-time-rotary
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then incremental positioning moves and inverse-time rotary feedrate moves resolve to accurate toolpath geometry and finite cycle time
    And standalone G-code verification reports zero critical crashes or collisions

  @ignore
  Scenario: Opening external G-code with Fusion-style inch stock and tool headers and cylindrical rotary headers extracts stock and tooling metadata
    Given an external G-code program with fusion-inch-and-cylindrical-headers
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot extracts the inch stock dimensions, cutter definitions, and cylindrical rotary stock metadata from the program headers

  @ignore
  Scenario: Standalone backplot distinguishes initial-plane from retract-plane canned drilling cycles and flags malformed cycles
    Given an external G-code program with canned-cycle-retract-planes-and-faults
    When I open the external G-code file in standalone backplot mode
    Then canned drilling cycles return to the initial plane or retract plane according to the active return mode
    And malformed canned drilling cycles surface explicit line-numbered diagnostics

  @ignore
  Scenario: Opening external G-code containing hazardous controller codes reports line-numbered warnings for every unsafe code
    Given an external G-code program with hazardous-controller-codes
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports explicit line-numbered warnings for coordinate rotation, scaling, probing, threading, rigid tapping, smoothing, and subprogram return codes
