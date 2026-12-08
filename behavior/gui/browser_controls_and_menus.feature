@gui @browser
Feature: Project Browser Controls, Inline Renaming, and Context Menus
  As a CNC Machinist
  I want Project Browser row controls to stay stationary on hover with Delete safely isolated, inline renaming to commit or cancel cleanly, and context menu actions to support Undo
  So that I can manage operations, keep-out regions, setups, fixtures, and tools in the Project Browser safely and efficiently

  Scenario: Hovering over a hidden operation's visibility or suppression control keeps it stationary and prevents Delete from appearing under the cursor
    Given an open project with a hidden operation in the Project Browser
    When I hover over the hidden operation visibility control in the Project Browser
    And I click the operation visibility control in the Project Browser
    Then the operation hover controls remain stationary with Delete positioned strictly to the left
    And clicking the operation visibility control toggles state without deleting the item

  Scenario: Hovering over keep-out and setup rows in the Project Browser keeps status controls stationary and places Delete leftmost
    Given an open project with a keep-out region and setups in the Project Browser
    When I hover over the keep-out region suppression control in the Project Browser
    And I click the keep-out suppression control in the Project Browser
    And I hover over the single setup row in the Project Browser
    And I hover over the first setup row after adding a second setup in the Project Browser
    Then the keep-out region hover controls remain stationary with Delete positioned strictly to the left
    And clicking the keep-out suppression control toggles state without deleting the item
    And the setup hover controls remain stationary with Delete positioned strictly to the left

  Scenario: Renaming an item inline in the Project Browser commits on Enter, cancels on Escape, and supports atomic Undo
    Given an open project with a named operation in the Project Browser
    When I start inline renaming on the operation in the Project Browser
    And I finish inline renaming on the operation by canceling with Escape
    And I finish inline renaming on the operation by committing a new name with Enter
    And I invoke Undo
    Then inline renaming cancels and preserves the original operation name
    And inline renaming commits and applies the new operation name
    And Undo restores the prior project state

  Scenario: Project Browser context menu actions apply or suppress keep-out regions, duplicate setups and fixtures, and sync tools from the machine library with Undo
    Given an open project with full project items for context menu actions in the Project Browser
    When I apply and suppress the keep-out region from its Project Browser context menu
    And I invoke Undo
    And I duplicate the setup from its Project Browser context menu
    And I invoke Undo
    And I sync the embedded tool from the machine library via the Project Browser context menu
    And I invoke Undo
    And I duplicate the fixture from its Project Browser context menu
    And I invoke Undo
    And I collapse and expand all tree children from the project root context menu
    Then applying and suppressing the keep-out region updates the operation and reverts cleanly on Undo
    And duplicating the setup or fixture updates the project and reverts cleanly on Undo
    And syncing the embedded tool from the machine library marks affected operations as out of date and reverts cleanly on Undo
    And collapsing and expanding all tree children hides and reveals nested items in the Project Browser
