@machines @post @gcode
Feature: Split-by-Tool and Dialect Post-Processing
  As a CNC Machinist
  I want post-processing to support split-by-tool output, inch units with native or expanded canned drill cycles, and 4th-axis rotary dialects
  So that my G-code matches the capabilities of both manual 3-axis routers and 4th-axis CNC mills

  Scenario: Posting a multi-tool setup with a split-by-tool post-processor writes separate ordered G-code files with setup header summaries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a target machine of class split-by-tool
    And a setup containing generated operations that use distinct tools
    When I post G-code for the setup
    Then the posted output contains separate ordered G-code files per tool with setup header summaries
    And the split-by-tool G-code files contain no automatic tool-change commands

  Scenario Outline: Posting an inch deep-peck drilling setup in <mode> mode emits <output>
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And the drilling operation uses deep-peck cycles on unique plate holes
    When I generate toolpaths for the setup
    And I post G-code using an inch <mode> drill-cycle post-processor
    Then the <mode> inch drilling output emits <output>

    Examples:
      | mode     | output                              |
      | native   | canned-cycles-at-scaled-inch-coords |
      | expanded | expanded-linear-peck-moves          |

  Scenario: Posting a simultaneous 4th-axis spiral setup emits inverse-time feedrates and restores feed-per-minute mode
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the rotary setup uses a continuous spiral pass
    When I generate toolpaths for the setup
    And I post G-code using a simultaneous 4th-axis post-processor
    Then the simultaneous 4th-axis G-code emits inverse-time feedrates with rotary axis motion and restores feed-per-minute mode

  Scenario: Posting a rotary-wrap setup maps rotary travel onto the configured linear axis
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the rotary setup uses a continuous spiral pass
    When I generate toolpaths for the setup
    And I post G-code using a rotary-wrap post-processor
    Then the rotary-wrap G-code maps rotary travel onto the configured linear axis without raw rotary axis commands
