@cam @tools
Feature: Canonical Cutter Defaults and Unified CLI and MCP Domain Parsers
  As a CNC Machinist
  I want specialty cutter defaults, micro bull-nose validation, operation stepover edits, and domain parameter parsers to behave identically across GUI, CLI, and automation interfaces
  So that specialty tools never silently turn into flat endmills, stepover updates always take effect, and malformed parameters always fail with explicit errors

  @ignore
  Scenario Outline: Adding a <cutter> cutter produces valid canonical geometry across all interfaces
    Given a variable "dia" with an arbitrary value between 6.0 and 12.0
    And a new empty project
    When I add a default <cutter> cutter of diameter $dia mm
    Then the added project tool has cutter kind <cutter>
    And the added project tool has cutting diameter $dia mm within 0.01 mm
    And tool validation accepts the added project tool with zero errors

    Examples:
      | cutter          |
      | thread-mill     |
      | lollipop-cutter |
      | slot-mill       |
      | dovetail-cutter |
      | face-mill       |
      | twist-drill     |

  @ignore
  Scenario: Adding a micro bull-nose cutter keeps corner radius strictly below half the cutting diameter
    Given a variable "micro_dia" with an arbitrary value between 0.15 and 0.35
    And a new empty project
    When I add a default bull-nose cutter of diameter $micro_dia mm
    Then the added project tool corner radius is strictly less than half of $micro_dia mm
    And tool validation accepts the added project tool with zero errors

  @ignore
  Scenario Outline: Updating stepover on a <strategy> operation persists the requested stepover value
    Given a variable "stepover" with an arbitrary value between 0.4 and 1.5
    And a setup containing a <strategy> operation
    When I set the operation stepover to $stepover mm
    Then the <strategy> operation records effective stepover $stepover mm within 0.01 mm

    Examples:
      | strategy          |
      | 2d-adaptive       |
      | 2d-contour        |
      | 3d-pencil         |
      | rotary-2-linear   |
      | rotary-4-axis-sim |
      | slot-undercut     |
      | dovetail          |

  @ignore
  Scenario Outline: Providing an invalid <input_kind> input is rejected with an explicit parse error
    Given a setup with a 2d-pocket operation
    When I submit an invalid <input_kind> parameter value
    Then parameter validation rejects the invalid <input_kind> input with a <input_kind> parse error

    Examples:
      | input_kind        |
      | stock-anchor      |
      | height-expression |
      | cutter-kind       |
      | non-positive-rpm  |
