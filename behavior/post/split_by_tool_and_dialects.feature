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

  Scenario: Posting with inch units and native canned drill cycles emits inch mode and canned drill cycles, while expanding cycles when required by the post-processor
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a twist-drill cutter
    And the operation uses generated-inch-peck-drilling
    When I post G-code for each configured post-processor
    Then the native inch drilling output emits canned-cycles-at-scaled-inch-coords
    And the expanded inch drilling output emits expanded-linear-peck-moves

  Scenario: Posting a simultaneous 4th-axis setup emits inverse-time feedrates, while a rotary-wrap post-processor maps rotary moves onto the configured linear axis
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the operation uses generated-rotary-post-spiral
    When I post G-code for each configured post-processor
    Then the simultaneous 4th-axis G-code emits inverse-time feedrates with rotary axis motion and restores feed-per-minute mode
    And the rotary-wrap G-code maps rotary travel onto the configured linear axis without raw rotary axis commands
