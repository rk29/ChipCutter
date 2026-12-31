@cli @mcp @tools @setup @workholding
Feature: CLI and MCP specialty tool edits, Setup WCS configuration, and workholding commands
  As a CNC machinist
  I want specialty cutter geometry updates, Setup WCS configuration, sketch entity moves, and workholding fixture CRUD commands to persist validated changes
  So that automated pipelines configure tools, datums, sketches, and fixtures without manual GUI edits

  Scenario Outline: Editing <cutter> cutter geometry via CLI or MCP updates validated tool parameters
    Given a project prepared with a <cutter> cutter for surface editing
    When I edit the <cutter> cutter geometry through the active surface
    Then the edited <cutter> cutter persists the updated geometry dimensions

    Examples:
      | cutter           |
      | flat-endmill     |
      | bull-nose        |
      | tapered-ball     |
      | chamfer-mill     |
      | twist-drill      |
      | face-mill        |
      | thread-mill      |
      | lollipop-endmill |

  Scenario Outline: Editing undercut <cutter> cutter geometry via CLI or MCP updates neck and flank dimensions
    Given a project prepared with an undercut <cutter> cutter for surface editing
    When I edit the undercut <cutter> cutter geometry through the active surface
    Then the edited undercut <cutter> cutter persists the updated dimensions

    Examples:
      | cutter          |
      | slot-mill       |
      | dovetail-cutter |

  Scenario Outline: Configuring Setup WCS mode <mode> and moving sketch entities via CLI or MCP
    Given a STEP project prepared for surface Setup WCS and sketch editing for <mode>
    When I apply the surface Setup WCS or sketch edit for <mode>
    Then the persisted project reflects the <mode> WCS or sketch update

    Examples:
      | mode                       |
      | wcs-model-box-anchor       |
      | wcs-select-z-x-flipped     |
      | wcs-xy-plane-clocked       |
      | wcs-cad-feature-origin     |
      | wcs-fixture-datum-pin      |
      | sketch-move-delta-and-abs  |

  Scenario Outline: Managing Setup workholding fixtures and operation draft edits via CLI or MCP for <action>
    Given a STEP project prepared for surface workholding and operation editing for <action>
    When I execute the surface workholding or operation edit for <action>
    Then the persisted project satisfies the <action> workholding or operation contract

    Examples:
      | action                     |
      | workholding-vise-and-clamp |
      | workholding-fixture-plate  |
      | workholding-rotary-module  |
      | workholding-remove-fixture |
      | op-configure-rich-params   |
