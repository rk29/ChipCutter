@simulation @backplot
Feature: Standalone Backplot Radius-Mode Arcs, Incremental Rotary Motion, Canned Cycles, Headers, and Hazardous Codes
  As a CNC Machinist
  I want standalone G-code backplot to interpret radius-mode arcs, incremental and inverse-time rotary motion, Fusion-style inch and cylindrical stock headers, and initial-plane versus retract-plane canned drilling cycles while warning on impossible arcs, malformed cycles, and hazardous controller codes
  So that third-party and hand-edited G-code programs are thoroughly checked before reaching the machine

  Scenario: Backplotting radius-mode minor and major circular arcs matches analytical sweep length with zero crashes
    Given an external G-code program with r-mode-minor-and-major-arcs
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then both minor and major radius-mode arcs match their analytical sweep distance with zero parse diagnostics
    And standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

  Scenario: Opening an external G-code program with impossible radius-mode arcs reports line-numbered arc diagnostics
    Given an external G-code program with invalid-r-arc-faults
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports line-numbered diagnostics for oversized-chord and full-circle radius-mode arcs

  Scenario: Backplotting incremental G91 positioning resolves programmed cutting travel with zero crashes
    Given an external G-code program with incremental-g91-positioning
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then incremental G91 positioning resolves to the expected cutting travel with zero parse diagnostics
    And standalone G-code verification reports zero critical crashes or collisions

  Scenario: Backplotting inverse-time G93 rotary feedrate computes finite rotary cycle time with zero crashes
    Given an external G-code program with inverse-time-g93-rotary
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then inverse-time G93 rotary motion resolves the A rotary axis and finite cycle time with zero parse diagnostics
    And standalone G-code verification reports zero critical crashes or collisions

  Scenario: Opening external G-code with Fusion-style inch headers extracts inch stock dimensions and cutter definitions
    Given an external G-code program with fusion-inch-headers
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot extracts the Fusion inch stock dimensions and cutter diameters from program headers

  Scenario: Opening external G-code with cylindrical rotary headers extracts rotary cylinder stock metadata
    Given an external G-code program with cylindrical-rotary-headers
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot extracts the cylindrical rotary stock dimensions and rotary axis from program headers

  Scenario: Standalone backplot distinguishes G98 initial-plane retract from G99 R-plane retract in canned drilling cycles
    Given an external G-code program with canned-cycle-retract-planes
    When I open the external G-code file in standalone backplot mode
    Then canned drilling cycles return to the initial plane or retract plane according to the active return mode

  Scenario: Opening external G-code with malformed canned drilling cycles surfaces line-numbered diagnostics
    Given an external G-code program with malformed-canned-cycles
    When I open the external G-code file in standalone backplot mode
    Then malformed canned drilling cycles surface explicit line-numbered diagnostics

  Scenario Outline: Opening external G-code containing <hazard> reports an unsupported-code warning on line 2
    Given an external G-code file containing the <hazard> hazardous controller code on line 2
    When I open the external G-code file in standalone backplot mode
    Then standalone backplot reports an unsupported-code warning for <hazard> on line 2

    Examples:
      | hazard                  |
      | coordinate-rotation-g68 |
      | coordinate-scaling-g51  |
      | probing-g38             |
      | threading-g33           |
      | rigid-tapping-g84       |
      | smoothing-g5-1          |
      | subprogram-return-m99   |
